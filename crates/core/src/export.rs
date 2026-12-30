//! mp4 로 내보내기. 화면을 여러 코어로 그려 차례대로 ffmpeg 에 넘깁니다.

use crate::audio::{blocked, command};
use crate::paint::Canvas;
use crate::render::Renderer;
use crate::scene::FPS;
use crate::analyze::mmss;
use crate::Issue;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Condvar, Mutex};

/// bt709, 좁은 범위의 yuv420p
pub fn yuv420(c: &Canvas) -> Vec<u8> {
    let (w, h) = (c.w, c.h);
    let mut o = vec![0u8; w * h * 3 / 2];
    let (ys, uv) = o.split_at_mut(w * h);
    for (y, p) in ys.iter_mut().zip(c.px.chunks_exact(4)) {
        let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
        *y = ((11966 * r + 40254 * g + 4064 * b + (16 << 16) + 32768) >> 16) as u8;
    }
    let (us, vs) = uv.split_at_mut(w * h / 4);
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let (mut r, mut g, mut b) = (0, 0, 0);
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let i = ((y * 2 + dy) * w + x * 2 + dx) * 4;
                r += c.px[i] as i32;
                g += c.px[i + 1] as i32;
                b += c.px[i + 2] as i32;
            }
            let i = y * w / 2 + x;
            us[i] = ((-6596 * r - 22189 * g + 28784 * b + (128 << 18) + (1 << 17)) >> 18) as u8;
            vs[i] = ((28784 * r - 26145 * g - 2639 * b + (128 << 18) + (1 << 17)) >> 18) as u8;
        }
    }
    o
}

/// frames: 내보낼 프레임 범위. crf 는 작을수록 화질이 좋고 파일이 큼. `step` 은 (끝난 수, 전체 수).
/// 만든 파일의 자리를 돌려줌: 고른 이름을 쓸 수 없으면(재생기에서 열어 둔 때 등) 옆에 새 이름으로 남김
#[allow(clippy::too_many_arguments)]
pub fn export(
    r: &Renderer,
    ffmpeg: &Path,
    wav: &Path,
    out: &Path,
    frames: std::ops::Range<usize>,
    crf: u32,
    cancel: &AtomicBool,
    step: &dyn Fn(usize, usize),
) -> Result<PathBuf, Issue> {
    let fail = |e: String| Issue::with("export_failed", [e]);
    let total = frames.len();
    if total == 0 {
        return Err(fail("0".into()));
    }
    // 끝까지 다 만든 뒤에만 고른 이름이 됨
    let tmp = out.with_extension("part.mp4");
    let mut child = command(ffmpeg)
        .args(["-y", "-v", "error", "-nostats"])
        .args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709"])
        .args(["-s", &format!("{}x{}", r.scene.frame.w, r.scene.frame.h), "-r", "30", "-i", "pipe:0"])
        .args(["-ss", &format!("{:.6}", frames.start as f64 / FPS), "-t", &format!("{:.6}", total as f64 / FPS), "-i"])
        .arg(wav)
        .args(["-map", "0:v", "-map", "1:a:0", "-c:v", "libx264", "-crf", &crf.to_string(), "-preset", "veryfast", "-g", "60"])
        .args(["-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
        .args(["-c:a", "aac", "-b:a", "320k", "-movflags", "+faststart"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(blocked)?;
    let mut pipe = child.stdin.take().unwrap();
    let mut errs = child.stderr.take().unwrap();
    let log = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = errs.read_to_string(&mut s);
        s
    });

    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let ahead = cores * 3;
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    // 쓴 데까지의 번호. 너무 앞서 그리지 않게 기다림
    let (written, turn) = (Mutex::new(0usize), Condvar::new());
    let mut result = Ok(());
    let mut status: Result<std::process::ExitStatus, Issue> = Err(fail(String::new()));
    let child = Mutex::new(child);
    let over = AtomicBool::new(false);
    std::thread::scope(|s| {
        // ffmpeg 가 멈춰 있어도 취소가 듣게 따로 지켜봄
        s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.lock().unwrap().kill();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
        let (tx, rx) = mpsc::channel::<(usize, Option<Vec<u8>>)>();
        for _ in 0..cores {
            let tx = tx.clone();
            let (next, stop, written, turn, start) = (&next, &stop, &written, &turn, frames.start);
            s.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= total {
                    break;
                }
                let mut w = written.lock().unwrap();
                while i >= *w + ahead && !stop.load(Ordering::Relaxed) {
                    w = turn.wait(w).unwrap();
                }
                drop(w);
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                // 한 장을 그리다 죽어도 나머지가 영영 기다리지 않게
                let f = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| yuv420(&r.frame(start + i)))).ok();
                if tx.send((i, f)).is_err() {
                    break;
                }
            });
        }
        drop(tx);
        let mut wait = BTreeMap::new();
        let mut done = 0;
        'all: for (i, f) in rx {
            wait.insert(i, f);
            while let Some(f) = wait.remove(&done) {
                if cancel.load(Ordering::Relaxed) {
                    result = Err(Issue::new("export_cancelled"));
                    break 'all;
                }
                let Some(f) = f else {
                    result = Err(Issue::with("frame_failed", [mmss((frames.start + done) as f64 / FPS)]));
                    break 'all;
                };
                if let Err(e) = pipe.write_all(&f) {
                    result = Err(if cancel.load(Ordering::Relaxed) { Issue::new("export_cancelled") } else { fail(e.to_string()) });
                    break 'all;
                }
                done += 1;
                *written.lock().unwrap() = done;
                turn.notify_all();
                step(done, total);
            }
        }
        stop.store(true, Ordering::Relaxed);
        {
            let _g = written.lock().unwrap();
            turn.notify_all();
        }
        drop(pipe);
        // 끝까지 쓴 뒤 파일을 마무리하는 동안에도 취소할 수 있게 기다림
        status = loop {
            let mut c = child.lock().unwrap();
            // ffmpeg 쪽 문제면 까닭을 다 적고 끝나게 둠
            if result.as_ref().is_err_and(|e: &Issue| e.code != "export_failed") {
                let _ = c.kill();
            }
            match c.try_wait() {
                Ok(Some(s)) => break Ok(s),
                Ok(None) => {}
                Err(e) => break Err(fail(e.to_string())),
            }
            drop(c);
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        over.store(true, Ordering::Relaxed);
    });
    if result.is_ok() && cancel.load(Ordering::Relaxed) {
        result = Err(Issue::new("export_cancelled"));
    }
    let log = log.join().unwrap_or_default();
    let ok = status.as_ref().is_ok_and(|s| s.success());
    if result.is_ok() && ok {
        // 윈도우에서 있는 파일이 열려 있으면 바꿔치기할 수 없음. 다 만든 것을 버리지 않고 새 이름으로 둠
        for to in [out.to_path_buf(), crate::free_name(out, ".mp4")] {
            if crate::swap(&tmp, &to).is_ok() {
                return Ok(to);
            }
        }
        return Ok(tmp);
    }
    let _ = std::fs::remove_file(&tmp);
    if log.contains("No space left") {
        return Err(Issue::new("disk_full"));
    }
    let last = log.lines().last().unwrap_or("").to_string();
    match result {
        Err(e) if e.code != "export_failed" => Err(e),
        r => Err(fail(if last.is_empty() { r.err().map_or("ffmpeg".into(), |e| e.args.join(" ")) } else { last })),
    }
}

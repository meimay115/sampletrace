//! 소리 읽기. ffmpeg 로 풀어 모노 소리로 받습니다 (wav, mp3, ogg, wv 등).

use crate::Issue;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Sound {
    pub rate: u32,
    pub mono: Vec<f32>,
}

/// 앱 폴더 → PATH 차례로 찾습니다
pub fn find_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(exe)));
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside.into_iter().chain(std::env::split_paths(&path).map(|d| d.join(exe))).find(|p| p.is_file())
}

/// 터미널 창이 뜨지 않게 부릅니다
pub fn command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// ffmpeg 를 켜지 못함: 지워졌거나, 백신이나 권한에 막힘
pub fn blocked(e: std::io::Error) -> Issue {
    Issue::with("ffmpeg_blocked", [e.to_string()])
}

impl Sound {
    pub fn secs(&self) -> f64 {
        self.mono.len() as f64 / self.rate as f64
    }

    pub fn load(ffmpeg: &Path, file: &Path) -> Result<Sound, Issue> {
        Self::load_at(ffmpeg, file, None)
    }

    /// rate 를 주면 그 샘플레이트로 바꿔 받습니다
    pub fn load_at(ffmpeg: &Path, file: &Path, rate: Option<u32>) -> Result<Sound, Issue> {
        let fail = |why: String| {
            let n = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            Issue::with("audio_decode", [n, why])
        };
        let mut cmd = command(ffmpeg);
        cmd.args(["-v", "error", "-nostdin", "-i"]).arg(file);
        if let Some(r) = rate {
            cmd.args(["-ar", &r.to_string()]);
        }
        let out = cmd
            .args(["-map", "0:a:0", "-ac", "1", "-c:a", "pcm_f32le", "-f", "wav", "-"])
            .stdin(Stdio::null())
            .output()
            .map_err(blocked)?;
        let last = || String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("").to_string();
        parse_wav(&out.stdout).filter(|s| !s.mono.is_empty()).ok_or_else(|| fail(last()))
    }

    /// 소리가 나는 첫 곳과 끝 곳 (초). 10ms 씩 보고, 구간에서 가장 큰 값보다 `down_db` 넘게 작거나
    /// `floor_db` 보다 작으면 무음으로 봅니다. 전부 무음이면 None
    pub fn audible(&self, from: f64, to: f64, down_db: f32, floor_db: f32) -> Option<(f64, f64)> {
        let hop = (self.rate as usize / 100).max(1);
        let a = ((from * self.rate as f64) as usize).min(self.mono.len());
        let b = ((to * self.rate as f64) as usize).clamp(a, self.mono.len());
        let lv: Vec<f32> = self.mono[a..b]
            .chunks(hop)
            .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
            .collect();
        let top = lv.iter().cloned().fold(0.0, f32::max);
        let gate = (top * db(-down_db)).max(db(floor_db));
        let i = lv.iter().position(|x| *x > gate)?;
        let j = lv.iter().rposition(|x| *x > gate)?;
        let at = |k: usize| (a + k * hop) as f64 / self.rate as f64;
        Some((at(i).max(from), at(j + 1).min(to)))
    }
}

fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

fn parse_wav(b: &[u8]) -> Option<Sound> {
    if b.len() < 12 || &b[..4] != b"RIFF" {
        return None;
    }
    let le = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let (mut i, mut rate) = (12, 0);
    while let Some(n) = le(i + 4) {
        let body = i + 8;
        match &b[i..i + 4] {
            b"fmt " => rate = le(body + 4)?,
            // 파이프로 받으면 길이가 적히지 않으므로 끝까지
            b"data" if rate > 0 => {
                let mono = b[body..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
                return Some(Sound { rate, mono });
            }
            _ => {}
        }
        i = body + n as usize + (n as usize & 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_and_silence() {
        let Some(ff) = find_ffmpeg() else { return };
        let p = std::env::temp_dir().join(format!("sampletrace-a-{}.wav", std::process::id()));
        let s: Vec<f32> = (0..32000)
            .map(|i| if (8000..24000).contains(&i) { (i as f32 * 0.3).sin() * 0.5 } else { 0.0 })
            .collect();
        std::fs::write(&p, crate::testkit::wav(16000, &s)).unwrap();
        let a = Sound::load(&ff, &p).unwrap();
        assert_eq!((a.rate, a.secs()), (16000, 2.0));
        let (x, y) = a.audible(0.0, 2.0, 50.0, -60.0).unwrap();
        assert!((x - 0.5).abs() < 0.011 && (y - 1.5).abs() < 0.011, "{x} {y}");
        assert!(a.audible(0.0, 0.4, 50.0, -60.0).is_none());
        std::fs::write(&p, b"nope").unwrap();
        assert_eq!(Sound::load(&ff, &p).err().unwrap().code, "audio_decode");
        let _ = std::fs::remove_file(p);
    }
}

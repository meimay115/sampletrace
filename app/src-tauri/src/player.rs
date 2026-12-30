//! 소리 재생. FLPBox 의 player.rs 를 그대로 가져왔습니다. 소리 장치는 전용 스레드 하나가 쥐고 있습니다.
//!
//! 곡 전체를 메모리에 풀어 두고, 직접 만든 소리 줄기([`TrackSource`])가 그걸 읽습니다.
//! 재생 위치, 멈춤, 옮기기는 모두 공유 값([`Shared`])으로 주고받으므로
//! 옮길 때 곡을 다시 풀 필요가 없습니다.

use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// 이만큼 소리 장치가 소리를 가져가지 않으면 장치가 끊긴 것으로 보고 다시 엽니다.
const STALL_CHECK: Duration = Duration::from_millis(500);
const STALL_TICKS: u32 = 3;
/// 이보다 오래 멈춰 있다가 다시 재생하면, 그사이 바뀌었을지 모르는 기본 장치를 새로 엽니다.
const REOPEN_AFTER_IDLE: Duration = Duration::from_secs(10);

/// 재생 스레드와 화면 쪽이 같이 보는 값. 곡마다 새로 만듭니다.
struct Shared {
    samples: Arc<Vec<i16>>,
    channels: u16,
    sample_rate: u32,
    frames: u64,
    /// 지금 내보낸 위치 (프레임)
    pos: AtomicU64,
    /// 옮겨 달라는 위치 (프레임). -1 이면 없음
    seek: AtomicI64,
    playing: AtomicBool,
    /// 끝까지 갔는지
    ended: AtomicBool,
    /// false 가 되면 소리 줄기가 끝남 (다른 곡을 열 때)
    alive: AtomicBool,
    /// 소리 장치가 가져간 프레임 수 (멈춘 동안의 무음 포함). 장치가 끊겼는지 볼 때 씀
    pulls: AtomicU64,
    /// 재생 중 소리 장치가 끊겨 멈췄는지 (화면에 알려 줌)
    lost: AtomicBool,
}

/// 믹서에 넣는 소리 줄기. 멈춘 동안에는 무음을 내고, 끝나도 사라지지 않습니다.
struct TrackSource {
    sh: Arc<Shared>,
    /// 지금 읽는 프레임
    frame: u64,
    /// 프레임 안에서 몇 번째 채널인지
    phase: u16,
    /// 이번 프레임을 무음으로 낼지 (프레임 첫 채널에서 정함)
    silent: bool,
}

impl Iterator for TrackSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let ch = self.sh.channels.max(1);
        if self.phase == 0 {
            // 채널이 뒤섞이지 않게, 옮기기와 멈춤은 프레임 첫 칸에서만 반영합니다.
            if !self.sh.alive.load(Ordering::Relaxed) {
                return None;
            }
            let s = self.sh.seek.swap(-1, Ordering::AcqRel);
            if s >= 0 {
                self.frame = (s as u64).min(self.sh.frames);
                self.sh.ended.store(false, Ordering::Relaxed);
            }
            self.silent = !self.sh.playing.load(Ordering::Relaxed);
            if !self.silent && self.frame >= self.sh.frames {
                self.sh.playing.store(false, Ordering::Relaxed);
                self.sh.ended.store(true, Ordering::Relaxed);
                self.silent = true;
            }
            self.sh.pos.store(self.frame, Ordering::Relaxed);
            self.sh.pulls.fetch_add(1, Ordering::Relaxed);
        }
        let v = if self.silent {
            0.0
        } else {
            let i = self.frame as usize * ch as usize + self.phase as usize;
            self.sh.samples.get(i).map(|&x| x as f32 / 32768.0).unwrap_or(0.0)
        };
        self.phase += 1;
        if self.phase >= ch {
            self.phase = 0;
            if !self.silent {
                self.frame += 1;
            }
        }
        Some(v)
    }
}

impl rodio::Source for TrackSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(self.sh.channels.max(1)).expect("1 이상")
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(self.sh.sample_rate.max(1)).expect("1 이상")
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

enum Msg {
    /// 새 곡을 올림
    Load(Arc<Shared>, mpsc::Sender<Result<(), String>>),
    /// 재생을 시작함: 장치가 없거나 오래 쉬었으면 장치를 (다시) 엶
    Resume(mpsc::Sender<Result<(), String>>),
}

/// 화면에 보내는 재생 상태.
#[derive(serde::Serialize, Clone, Copy)]
pub struct Status {
    pub pos_ms: u64,
    pub playing: bool,
    pub ended: bool,
    pub device_lost: bool,
}

pub struct Player {
    tx: mpsc::Sender<Msg>,
    current: Mutex<Option<Arc<Shared>>>,
}

impl Player {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        std::thread::Builder::new()
            .name("재생".into())
            .spawn(move || run(rx))
            .expect("재생 스레드를 만들 수 없음");
        Player {
            tx,
            current: Mutex::new(None),
        }
    }

    fn ask(&self, make: impl FnOnce(mpsc::Sender<Result<(), String>>) -> Msg) -> Result<(), String> {
        let (rtx, rrx) = mpsc::channel();
        self.tx
            .send(make(rtx))
            .map_err(|_| "재생 스레드가 멈춤".to_string())?;
        rrx.recv()
            .map_err(|_| "재생 스레드가 멈춤".to_string())?
    }

    /// 새 곡을 올립니다 (멈춘 상태, 처음 위치).
    /// 소리 장치를 열지 못하면 Err 를 돌려주지만, 위치 옮기기와 메모는 그대로 됩니다.
    pub fn load(&self, samples: Vec<i16>, channels: u16, sample_rate: u32) -> Result<(), String> {
        if channels == 0 || sample_rate == 0 {
            return Err("채널 수나 샘플레이트가 0".into());
        }
        let frames = samples.len() as u64 / channels as u64;
        let sh = Arc::new(Shared {
            samples: Arc::new(samples),
            channels,
            sample_rate,
            frames,
            pos: AtomicU64::new(0),
            seek: AtomicI64::new(-1),
            playing: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            pulls: AtomicU64::new(0),
            lost: AtomicBool::new(false),
        });
        // 소리 장치가 없어도 메모는 보고 고칠 수 있게, 곡은 먼저 올려 둡니다.
        if let Some(old) = self.current.lock().expect("잠금").replace(sh.clone()) {
            old.alive.store(false, Ordering::Relaxed);
        }
        self.ask(|r| Msg::Load(sh, r))
    }

    fn with<T>(&self, f: impl FnOnce(&Shared) -> T) -> Option<T> {
        self.current.lock().expect("잠금").as_deref().map(f)
    }

    /// 재생합니다. 소리 장치를 열 수 없으면 Err (위치는 그대로).
    pub fn play(&self) -> Result<(), String> {
        if self.with(|_| ()).is_none() {
            return Ok(());
        }
        // 장치를 먼저 챙긴 뒤에 재생을 켭니다 (새 장치에서 소리가 중간부터 나지 않게).
        let r = self.ask(Msg::Resume);
        self.with(|sh| {
            // 끝에서 다시 누르면 처음부터
            if sh.ended.load(Ordering::Relaxed) || sh.pos.load(Ordering::Relaxed) >= sh.frames {
                sh.seek.store(0, Ordering::Release);
                sh.pos.store(0, Ordering::Relaxed);
                sh.ended.store(false, Ordering::Relaxed);
            }
            if r.is_ok() {
                sh.lost.store(false, Ordering::Relaxed);
                sh.playing.store(true, Ordering::Relaxed);
            }
        });
        r
    }

    pub fn pause(&self) {
        self.with(|sh| sh.playing.store(false, Ordering::Relaxed));
    }

    /// ms 위치로 옮깁니다. 재생 중이면 계속 재생합니다.
    pub fn seek_ms(&self, ms: u64) {
        self.with(|sh| {
            let f = (ms.saturating_mul(sh.sample_rate as u64) / 1000).min(sh.frames);
            sh.seek.store(f as i64, Ordering::Release);
            // 화면이 바로 새 위치를 보도록 (소리 줄기가 곧 같은 값을 씀)
            sh.pos.store(f, Ordering::Relaxed);
            sh.ended.store(false, Ordering::Relaxed);
        });
    }

    pub fn status(&self) -> Status {
        self.with(|sh| {
            let pending = sh.seek.load(Ordering::Acquire);
            let pos = if pending >= 0 {
                pending as u64
            } else {
                sh.pos.load(Ordering::Relaxed)
            };
            Status {
                pos_ms: pos * 1000 / sh.sample_rate.max(1) as u64,
                playing: sh.playing.load(Ordering::Relaxed),
                ended: sh.ended.load(Ordering::Relaxed),
                device_lost: sh.lost.load(Ordering::Relaxed),
            }
        })
        .unwrap_or(Status {
            pos_ms: 0,
            playing: false,
            ended: false,
            device_lost: false,
        })
    }
}

/// 재생 스레드가 쥐고 있는 것들.
struct Device {
    sink: Option<rodio::MixerDeviceSink>,
    /// 지금 곡 (장치를 다시 열 때 같은 곡을 다시 붙임)
    cur: Option<Arc<Shared>>,
    /// 마지막으로 재생 중이던 때
    last_active: Instant,
    last_pulls: u64,
    stall_ticks: u32,
}

impl Device {
    /// 장치가 없으면 엽니다. `fresh` 면 있던 장치를 버리고 새로 엽니다.
    /// 장치를 새로 열었을 때만 지금 곡을 붙입니다 (같은 곡이 두 번 붙으면 두 배로 빨라지므로).
    fn ensure(&mut self, fresh: bool) -> Result<(), String> {
        if fresh {
            self.sink = None; // 버리면 붙어 있던 소리 줄기도 같이 사라짐
        }
        if self.sink.is_some() {
            return Ok(());
        }
        let mut s = rodio::DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("소리 장치를 열 수 없음: {e}"))?;
        s.log_on_drop(false);
        if let Some(sh) = &self.cur {
            attach(&s, sh);
        }
        self.sink = Some(s);
        self.stall_ticks = 0;
        Ok(())
    }

    fn idle_too_long(&self) -> bool {
        self.last_active.elapsed() > REOPEN_AFTER_IDLE
    }

    /// 주기적으로: 장치가 소리를 가져가지 않으면 끊긴 것이므로 다시 엶.
    fn tick(&mut self) {
        let Some(sh) = self.cur.clone() else { return };
        if sh.playing.load(Ordering::Relaxed) {
            self.last_active = Instant::now();
        }
        if self.sink.is_none() {
            return;
        }
        let p = sh.pulls.load(Ordering::Relaxed);
        if p != self.last_pulls {
            self.last_pulls = p;
            self.stall_ticks = 0;
            return;
        }
        self.stall_ticks += 1;
        if self.stall_ticks >= STALL_TICKS {
            // 다시 열지 못하면 장치 없이 둡니다. 다음 재생 때 또 엶.
            if self.ensure(true).is_err() {
                self.sink = None;
                if sh.playing.swap(false, Ordering::Relaxed) {
                    sh.lost.store(true, Ordering::Relaxed);
                }
            }
        }
    }
}

fn attach(sink: &rodio::MixerDeviceSink, sh: &Arc<Shared>) {
    sink.mixer().add(TrackSource {
        sh: sh.clone(),
        frame: sh.pos.load(Ordering::Relaxed),
        phase: 0,
        silent: true,
    });
}

fn run(rx: mpsc::Receiver<Msg>) {
    // 소리 장치는 처음 곡을 열 때 엽니다 (장치가 없어도 앱은 뜨게).
    let mut dev = Device {
        sink: None,
        cur: None,
        last_active: Instant::now(),
        last_pulls: 0,
        stall_ticks: 0,
    };
    loop {
        match rx.recv_timeout(STALL_CHECK) {
            Ok(Msg::Load(sh, reply)) => {
                dev.cur = Some(sh.clone());
                dev.last_pulls = 0;
                dev.stall_ticks = 0;
                let r = if dev.sink.is_some() && !dev.idle_too_long() {
                    attach(dev.sink.as_ref().expect("있음"), &sh);
                    Ok(())
                } else {
                    let fresh = dev.sink.is_some();
                    dev.ensure(fresh)
                };
                let _ = reply.send(r);
            }
            Ok(Msg::Resume(reply)) => {
                let fresh = dev.sink.is_some() && dev.idle_too_long();
                let r = dev.ensure(fresh);
                if r.is_ok() {
                    dev.last_active = Instant::now();
                }
                let _ = reply.send(r);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => dev.tick(),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(samples: Vec<i16>, ch: u16) -> Arc<Shared> {
        let frames = samples.len() as u64 / ch as u64;
        Arc::new(Shared {
            samples: Arc::new(samples),
            channels: ch,
            sample_rate: 10,
            frames,
            pos: AtomicU64::new(0),
            seek: AtomicI64::new(-1),
            playing: AtomicBool::new(true),
            ended: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            pulls: AtomicU64::new(0),
            lost: AtomicBool::new(false),
        })
    }

    fn src(sh: &Arc<Shared>) -> TrackSource {
        TrackSource {
            sh: sh.clone(),
            frame: 0,
            phase: 0,
            silent: true,
        }
    }

    /// 시험용 값: 정수 n 을 i16 샘플로
    fn q(n: i32) -> i16 {
        (n * 1024) as i16
    }
    /// 그 샘플이 소리 줄기에서 나올 때의 값
    fn f(n: i32) -> Option<f32> {
        Some(q(n) as f32 / 32768.0)
    }

    #[test]
    fn seek_keeps_channels_in_order() {
        // 스테레오: 왼쪽은 프레임 번호, 오른쪽은 음수
        let s: Vec<i16> = (0..10).flat_map(|i| [q(i), q(-i)]).collect();
        let sh = shared(s, 2);
        let mut t = src(&sh);
        assert_eq!(t.next(), f(0)); // L0
        sh.seek.store(5, Ordering::Release); // 프레임 중간에 옮기기 요청
        assert_eq!(t.next(), f(0)); // R0 는 그대로
        assert_eq!(t.next(), f(5)); // 다음 프레임부터 5
        assert_eq!(t.next(), f(-5));
        assert_eq!(sh.pos.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn pause_outputs_silence_and_holds_position() {
        let s: Vec<i16> = (0..10).map(|i| q(i + 1)).collect();
        let sh = shared(s, 1);
        let mut t = src(&sh);
        assert_eq!(t.next(), f(1));
        assert_eq!(t.next(), f(2));
        sh.playing.store(false, Ordering::Relaxed);
        assert_eq!(t.next(), Some(0.0));
        assert_eq!(t.next(), Some(0.0));
        assert_eq!(sh.pos.load(Ordering::Relaxed), 2);
        // 멈춘 동안에도 장치가 가져간 횟수는 늘어남 (끊김 감지용)
        assert_eq!(sh.pulls.load(Ordering::Relaxed), 4);
        sh.playing.store(true, Ordering::Relaxed);
        assert_eq!(t.next(), f(3));
    }

    #[test]
    fn end_stops_and_marks_ended() {
        let sh = shared(vec![q(1), q(1)], 1);
        let mut t = src(&sh);
        t.next();
        t.next();
        assert_eq!(t.next(), Some(0.0));
        assert!(sh.ended.load(Ordering::Relaxed));
        assert!(!sh.playing.load(Ordering::Relaxed));
        sh.alive.store(false, Ordering::Relaxed);
        assert_eq!(t.next(), None);
    }

    #[test]
    fn reattached_source_resumes_at_position() {
        let s: Vec<i16> = (0..10).map(q).collect();
        let sh = shared(s, 1);
        sh.pos.store(7, Ordering::Relaxed);
        // 장치를 다시 열 때 붙이는 소리 줄기는 지금 위치부터
        let mut t = TrackSource {
            sh: sh.clone(),
            frame: sh.pos.load(Ordering::Relaxed),
            phase: 0,
            silent: true,
        };
        assert_eq!(t.next(), f(7));
    }
}

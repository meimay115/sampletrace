//! 곡 하나를 열어 둔 상태: zip, 분석 결과, 파형. 창과 명령줄이 함께 씁니다.

use crate::analyze::{analyze, mmss, Analysis};
use crate::audio::Sound;
use crate::flp::Flp;
use crate::package::{quick_hash, Package};
use crate::project::{mix_peaks, Known, Project, RowView};
use crate::paint::Canvas;
use crate::render::{cells, song_shape, squeeze, Renderer};
use crate::scene::{Peaks, Scene, PEAK_RATE};
use crate::start::{self, Found, Hints};
use crate::Issue;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// 닫으면 지워지는 폴더
pub struct Temp(PathBuf);
impl Temp {
    pub fn new() -> Result<Temp, Issue> {
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!("sampletrace-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&p).map_err(|e| Issue::with("io", [format!("{}: {e}", p.display())]))?;
        Ok(Temp(p))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    /// 지난번에 갑자기 꺼져 남은 폴더를 지움 (하루 넘은 것만)
    pub fn sweep() {
        let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let ours = name.strip_prefix("sampletrace-").is_some_and(|r| r.split('-').count() == 2 && r.chars().all(|c| c.is_ascii_digit() || c == '-'));
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 86_400);
            if ours && old {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 샘플 커버를 담아 두는 크기
pub const COVER: usize = 256;

/// 열어 둔 곡을 완성곡의 시각에 맞춘 것. 소리와 그림은 `Shared` 를 함께 씀
pub struct Engine {
    /// 완성곡의 0초에서 시작하게 옮긴 flp
    pub flp: Flp,
    pub analysis: Analysis,
    /// 완성곡의 0초가 플레이리스트의 몇째 박인지
    pub start: f64,
    shared: Arc<Shared>,
}
impl std::ops::Deref for Engine {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.shared
    }
}

pub struct Shared {
    /// 파일에 적힌 그대로
    raw: Flp,
    issues: Vec<Issue>,
    lengths: HashMap<String, f64>,
    /// 스스로 찾은 시작 자리
    pub found: Found,
    /// 맞춰 놓은 자리에서 완성곡이 어긋나기 시작하는 곳 (초)
    drift: Option<f64>,
    pub flp_name: String,
    pub ffmpeg: PathBuf,
    /// 완성곡
    pub wav: PathBuf,
    /// 열 때의 완성곡 파일 크기와 고친 때
    stamp: Option<(u64, std::time::SystemTime)>,
    pub song_secs: f64,
    pub song: Vec<f32>,
    /// 타임라인을 크게 볼 때 쓰는 자세한 크기
    pub song_fine: Vec<f32>,
    /// 샘플 경로 → 풀어 둔 파일
    pub files: HashMap<String, PathBuf>,
    /// 샘플 경로 → quick_hash
    pub hashes: HashMap<String, String>,
    peaks: HashMap<String, Arc<Peaks>>,
    mixed: Mutex<HashMap<String, Arc<Peaks>>>,
    pics: Mutex<HashMap<PathBuf, Option<Arc<Canvas>>>>,
    _temp: Temp,
}

fn stamp(p: &Path) -> Option<(u64, std::time::SystemTime)> {
    p.metadata().ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

/// 여러 일을 코어 수만큼 나눠 함
pub fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(items.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(x) = items.get(i) else { break };
                let r = f(x);
                out.lock().unwrap()[i] = Some(r);
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(Option::unwrap).collect()
}

impl Engine {
    /// `start`: 정해 둔 시작 자리 (박). `step`: (끝난 수, 전체 수)
    pub fn open(ffmpeg: &Path, package: &Path, wav: &Path, links: &BTreeMap<String, PathBuf>, start: Option<f64>, step: &(dyn Fn(usize, usize) + Sync)) -> Result<Engine, Issue> {
        let stamp = stamp(wav);
        let mut p = Package::open(package)?;
        let temp = Temp::new()?;
        let mut issues = std::mem::take(&mut p.issues);
        let mut files = HashMap::new();
        let mut paths: Vec<String> = p.members.keys().cloned().collect();
        paths.sort();
        for path in &paths {
            match p.extract(path, temp.path()) {
                Ok(f) => {
                    files.insert(path.clone(), f);
                }
                Err(e) => issues.push(e),
            }
        }
        // 직접 고른 파일이 zip 보다 앞섬
        for (k, f) in links.iter().filter(|(k, f)| f.is_file() && p.flp.channels.iter().any(|c| c.path.as_ref() == Some(*k))) {
            files.insert(k.clone(), f.clone());
            if !paths.contains(k) {
                paths.push(k.clone());
            }
            let name = k.rsplit(['\\', '/']).next().unwrap_or(k);
            issues.retain(|i| !(matches!(i.code, "sample_missing" | "sample_guess") && i.args[0] == name));
        }
        let jobs: Vec<Option<&String>> = std::iter::once(None).chain(paths.iter().filter(|p| files.contains_key(*p)).map(Some)).collect();
        let count = AtomicUsize::new(0);
        step(0, jobs.len());
        enum Got {
            Song(Sound, Vec<f32>, Vec<f32>),
            Sample(String, Peaks, String),
        }
        let got = parallel(&jobs, |j| {
            let r = match j {
                None => Sound::load_at(ffmpeg, wav, None).map(|s| {
                    let (a, b) = (song_shape(&s.mono, 1000), song_shape(&s.mono, 16000));
                    Got::Song(s, a, b)
                }),
                Some(k) => Sound::load_at(ffmpeg, &files[*k], Some(PEAK_RATE)).map(|s| {
                    Got::Sample(k.to_string(), Peaks::from_mono(&s.mono), quick_hash(&files[*k]).unwrap_or_default())
                }),
            };
            step(count.fetch_add(1, Ordering::Relaxed) + 1, jobs.len());
            r
        });
        let (mut song, mut peaks, mut hashes) = (None, HashMap::new(), HashMap::new());
        for (j, g) in jobs.iter().zip(got) {
            match g {
                Ok(Got::Song(a, b, c)) => song = Some((a, b, c)),
                Ok(Got::Sample(k, p, h)) => {
                    hashes.insert(k.clone(), h);
                    peaks.insert(k, Arc::new(p));
                }
                // 완성곡은 꼭 있어야 하고, 샘플 하나쯤은 없어도 이어 감
                Err(e) if j.is_none() => return Err(e),
                Err(mut e) => {
                    if let Some(f) = j.and_then(|j| j.rsplit(['\\', '/']).next()) {
                        e.args[0] = f.to_string();
                    }
                    issues.push(e)
                }
            }
        }
        let (sound, song, song_fine): (Sound, _, _) = song.unwrap();
        let song_secs = sound.secs();
        let lengths: HashMap<String, f64> = peaks.iter().map(|(k, p)| (k.clone(), p.secs())).collect();
        let hints = Hints { range: p.flp.selection.map(|(a, b)| (a as f64 / p.flp.ppq as f64, b as f64 / p.flp.ppq as f64)) };
        let found = start::find(&analyze(&p.flp, &lengths), &hints, &sound.mono, sound.rate, &|k| peaks.get(k).cloned());
        let drift = start::drift(&analyze(&p.flp, &lengths), &sound.mono, sound.rate, &|k| peaks.get(k).cloned(), found.beat * 60.0 / p.flp.tempo);
        let shared = Shared {
            raw: p.flp,
            issues,
            lengths,
            found,
            drift,
            flp_name: p.flp_name,
            ffmpeg: ffmpeg.to_path_buf(),
            wav: wav.to_path_buf(),
            stamp,
            song_secs,
            song,
            song_fine,
            files,
            hashes,
            peaks,
            mixed: Default::default(),
            pics: Default::default(),
            _temp: temp,
        };
        Ok(Engine::fit(Arc::new(shared), start))
    }

    /// 시작 자리를 옮긴 것. None 이면 스스로 찾은 자리
    pub fn at(&self, start: Option<f64>) -> Engine {
        Engine::fit(self.shared.clone(), start)
    }

    fn fit(shared: Arc<Shared>, start: Option<f64>) -> Engine {
        let (raw, secs) = (&shared.raw, shared.song_secs);
        let tick = |beat: f64| (beat * raw.ppq as f64).round() as i64;
        let from = tick(start.unwrap_or(shared.found.beat));
        let beat = from as f64 / raw.ppq as f64;
        let flp = raw.window(from, tick(secs * raw.tempo / 60.0), &shared.lengths);
        let mut analysis = analyze(&flp, &shared.lengths);
        analysis.phase = (-from).rem_euclid(raw.ppq as i64) as f64 / raw.ppq as f64;
        if start.is_none() {
            let whole = analyze(raw, &shared.lengths).secs;
            let place = [(beat / 4.0).floor() as i64 + 1, beat.rem_euclid(4.0) as i64 + 1].map(|x| x.to_string());
            match (from, shared.found.sure) {
                (0, true) => {}
                (0, false) if start::same_length(whole, secs) => analysis.check_length(secs),
                (_, true) => analysis.issues.push(Issue::with("start_found", place)),
                (_, false) => analysis.issues.push(Issue::with("start_unsure", place)),
            }
            if let Some(t) = shared.drift {
                analysis.issues.push(Issue::with("drift", [mmss(t)]));
            }
        }
        analysis.issues.extend(shared.issues.iter().cloned());
        Engine { flp, analysis, start: beat, shared }
    }

    /// 완성곡 파일이 열 때 그대로인지
    pub fn same_song(&self) -> bool {
        self.stamp == stamp(&self.wav)
    }

    pub fn peaks(&self, path: &str) -> Option<&Arc<Peaks>> {
        self.peaks.get(path)
    }

    /// 줄 하나의 파형. 묶인 스템은 소리를 더해서 다시 잼
    fn team_peaks(&self, team: &[&RowView]) -> Option<Arc<Peaks>> {
        let have: Vec<&&RowView> = team.iter().filter(|v| self.peaks.contains_key(&v.path)).collect();
        let first = have.first()?;
        if have.len() == 1 && !first.reversed {
            return self.peaks.get(&first.path).cloned();
        }
        let key = have.iter().map(|v| v.key.as_str()).collect::<Vec<_>>().join("\n");
        if let Some(p) = self.mixed.lock().unwrap().get(&key) {
            return Some(p.clone());
        }
        let p = if have.len() == 1 {
            self.peaks[&first.path].as_ref().clone().reversed()
        } else {
            let parts: Vec<Vec<f32>> = parallel(&have, |v| {
                Sound::load_at(&self.ffmpeg, &self.files[&v.path], Some(PEAK_RATE)).map(|s| s.mono).unwrap_or_default()
            });
            mix_peaks(&parts, first.reversed)
        };
        let p = Arc::new(p);
        self.mixed.lock().unwrap().insert(key, p.clone());
        Some(p)
    }

    /// 샘플 커버. 열 수 없으면 None
    pub fn pic(&self, p: &Path) -> Option<Arc<Canvas>> {
        let mut g = self.pics.lock().unwrap();
        g.entry(p.to_path_buf()).or_insert_with(|| Canvas::square(p, COVER).map(Arc::new)).clone()
    }

    pub fn table(&self, p: &Project, known: &HashMap<String, Known>) -> Vec<RowView> {
        p.table(&self.analysis, known)
    }

    pub fn renderer(&self, p: &Project, table: &[RowView]) -> Result<Renderer, Issue> {
        let spec = p.scene(&self.flp, &self.analysis, table, self.song_secs, &|t| self.team_peaks(t), &|p| self.pic(p));
        let n = cells(spec.frame);
        let song = if n == self.song.len() { self.song.clone() } else { squeeze(&self.song_fine, n) };
        let look = p.look(song, self.analysis.bpm, &|p| self.pic(p));
        Ok(Renderer::new(Scene::build(&spec), &look))
    }
}

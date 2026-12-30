// 릴리스 빌드에서는 검은 콘솔 창을 띄우지 않음
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod names;
mod player;

use rusqlite::Connection;
use sampletrace_core::analyze::mmss;
use sampletrace_core::engine::{Engine, Temp};
use sampletrace_core::export::export as export_mp4;
use sampletrace_core::engine::COVER;
use sampletrace_core::project::{pattern_key, BackChoice, Edit, Known, Part, Project, RowView, Settings};
use sampletrace_core::render::Renderer;
use sampletrace_core::scene::FPS;
use sampletrace_core::start::Found;
use sampletrace_core::{audio, free_name, pages, with_ext, write_safe, Issue};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::ipc::Response;
use tauri::{Emitter, Manager, State};

type Res<T> = Result<T, Issue>;

/// 한 곳에서 문제가 생겨도 다음 일이 줄줄이 멈추지 않게, 망가진 잠금도 그대로 이어 씀
trait Hold<T> {
    fn hold(&self) -> MutexGuard<'_, T>;
}
impl<T> Hold<T> for Mutex<T> {
    fn hold(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Config {
    /// "" 이면 컴퓨터 언어
    lang: String,
    recent: Vec<PathBuf>,
    ffmpeg: Option<PathBuf>,
    /// 마지막으로 쓴 아티스트 이름. 새 곡에 미리 채움
    artist: String,
    /// 새 곡에 쓸 설정
    settings: Settings,
    /// 작은 파일로 내보내기
    small: bool,
}

struct Session {
    engine: Arc<Engine>,
    project: Project,
    file: Option<PathBuf>,
    undo: Vec<Project>,
    redo: Vec<Project>,
    known: HashMap<String, Known>,
    table: Vec<RowView>,
    renderer: Arc<Renderer>,
    version: u64,
    dirty: bool,
}

struct App {
    dir: PathBuf,
    config: Mutex<Config>,
    names: Mutex<Connection>,
    /// 커버 파일 → 표에 보일 작은 그림
    thumbs: Mutex<HashMap<PathBuf, String>>,
    session: Mutex<Option<Session>>,
    /// 다시 그리기를 한 번에 하나씩
    building: Mutex<()>,
    song: player::Player,
    sample: player::Player,
    cancel: AtomicBool,
    exporting: AtomicBool,
    version: AtomicU64,
}
type S<'a> = State<'a, Arc<App>>;

#[derive(Serialize)]
struct View {
    version: u64,
    title: String,
    artist: String,
    cover: Option<PathBuf>,
    background: BackChoice,
    wav: PathBuf,
    package: PathBuf,
    file: Option<PathBuf>,
    dirty: bool,
    can_undo: bool,
    can_redo: bool,
    fl_version: String,
    bpm: f64,
    beats: f64,
    /// 완성곡의 0초가 플레이리스트의 몇째 박인지
    start: f64,
    /// 직접 정한 것이 아님
    auto_start: bool,
    found: Found,
    /// 첫 박까지 (초). 박 중간에서 시작하는 곡이 아니면 0
    phase: f64,
    secs: f64,
    frames: usize,
    rows: Vec<RowOut>,
    /// 한 줄로 합칠지 물어볼 샘플들
    offers: Vec<Vec<String>>,
    /// 화면을 넘기는 곳 (초)
    pages: Vec<f64>,
    auto_pages: bool,
    /// 자동으로 찾은 첫 박이 틀릴 수 있음
    weak_pages: bool,
    /// '첫 박'으로 정한 곳 (초)
    marks: Vec<f64>,
    /// 구간의 첫 박들 (초)
    cuts: Vec<f64>,
    parts: Vec<PartOut>,
    range: Option<(f64, f64)>,
    settings: Settings,
    /// 새 곡에 쓰는 설정이 지금과 같은지
    settings_kept: bool,
    issues: Vec<Issue>,
    off: Vec<String>,
    /// 찾지 못한 샘플: (경로, 파일명)
    missing: Vec<(String, String)>,
    /// 재생선이 창 밖으로 나가는 곳 (초)
    bad: Vec<f64>,
}

#[derive(Serialize)]
struct PartOut {
    /// 시작하는 곳 (초)
    #[serde(flatten)]
    part: Part,
    thumb: Option<String>,
}

#[derive(Serialize)]
struct RowOut {
    #[serde(flatten)]
    row: RowView,
    has_sound: bool,
    /// 곡에서 울리는 구간과 그때의 원본 위치 (초): (t0, t1, s0, s1)
    spans: Vec<(f64, f64, f64, f64)>,
    /// 커버의 작은 그림 (data URL). 파일을 열 수 없으면 비어 있음
    thumb: Option<String>,
}

fn read_json<T: for<'a> Deserialize<'a> + Default>(p: &Path) -> T {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

impl App {
    fn save_config(&self) {
        let c = self.config.hold().clone();
        if let Ok(b) = serde_json::to_vec_pretty(&c) {
            let _ = write_safe(&self.dir.join("config.json"), &b);
        }
    }
    /// 지난번에 갑자기 꺼져 남은 작업. 이어서 열거나 버릴 때까지 새 자동 저장이 덮지 않게 켤 때 옮겨 둠
    fn recovered_path(&self) -> PathBuf {
        self.dir.join("recovered.json")
    }
    fn autosave_path(&self) -> PathBuf {
        self.dir.join("autosave.json")
    }
    fn ffmpeg(&self) -> Res<PathBuf> {
        let own = self.config.hold().ffmpeg.clone().filter(|p| p.is_file());
        own.or_else(audio::find_ffmpeg).ok_or(Issue::new("ffmpeg_missing"))
    }

    fn view(&self) -> Res<View> {
        let g = self.session.hold();
        let s = g.as_ref().ok_or(Issue::new("no_song"))?;
        let a = &s.engine.analysis;
        let spans = |r: &RowView| {
            if r.midi {
                let m = a.patterns.iter().find(|p| pattern_key(p) == r.key);
                return m.map(|p| p.spans.iter().map(|s| (s.0, s.1, 0.0, 0.0)).collect()).unwrap_or_default();
            }
            let m = a.samples.iter().find(|x| x.path == r.path && x.reversed == r.reversed);
            m.map(|x| x.clips.iter().map(|c| (c.t0, c.t1, c.s0, c.s1)).collect()).unwrap_or_default()
        };
        let mut missing: Vec<(String, String)> = vec![];
        for r in s.table.iter().filter(|r| !r.midi) {
            if s.engine.peaks(&r.path).is_none() && !missing.iter().any(|m| m.0 == r.path) {
                missing.push((r.path.clone(), r.file.clone()));
            }
        }
        let mut issues = a.issues.clone();
        for f in s.project.lost(&s.table, &|p| s.engine.pic(p)) {
            issues.push(Issue::with("image_lost", [f.file_name().unwrap_or_default().to_string_lossy().into_owned()]));
        }
        let letters = s.project.unwritable(&s.table);
        if !letters.is_empty() {
            issues.push(Issue::with("letters", [letters]));
        }
        let crowded = &s.renderer.scene.crowded;
        if !crowded.is_empty() {
            let more = if crowded.len() > 6 { " ..." } else { "" };
            issues.push(Issue::with("crowded", [crowded.iter().take(6).map(|c| mmss(c.0)).collect::<Vec<_>>().join(", ") + more]));
        }
        let mut bad: Vec<f64> = s.renderer.check().into_iter().map(|x| x.0).collect();
        bad.dedup_by(|a, b| *a - *b < 1.0);
        let p = &s.project;
        let auto = p.pages.is_empty().then(|| pages::guess(a, s.engine.song_secs, p.settings.bars));
        Ok(View {
            version: s.version,
            title: p.title.clone(),
            artist: p.artist.clone(),
            cover: p.cover.clone(),
            background: p.background.clone(),
            wav: p.wav.clone(),
            package: p.package.clone(),
            file: s.file.clone(),
            dirty: s.dirty,
            can_undo: !s.undo.is_empty(),
            can_redo: !s.redo.is_empty(),
            fl_version: a.version.clone(),
            bpm: a.bpm,
            beats: a.beats,
            start: s.engine.start,
            auto_start: p.start.is_none(),
            found: s.engine.found.clone(),
            phase: a.phase * 60.0 / a.bpm,
            secs: s.engine.song_secs,
            frames: s.renderer.scene.frames,
            rows: s
                .table
                .iter()
                .map(|r| RowOut { row: r.clone(), has_sound: s.engine.peaks(&r.path).is_some(), spans: spans(r), thumb: r.cover.as_deref().map(|p| self.thumb(&s.engine, p)) })
                .collect(),
            offers: p.offers(a, &s.table),
            pages: s.renderer.scene.pages.clone(),
            auto_pages: p.pages.is_empty(),
            weak_pages: auto.as_ref().is_some_and(|g| g.weak),
            marks: p.marks.iter().map(|b| b * 60.0 / a.bpm).collect(),
            cuts: auto.map_or(p.cuts.clone(), |g| g.cuts).iter().map(|b| b * 60.0 / a.bpm).collect(),
            parts: p
                .parts
                .iter()
                .map(|x| PartOut { part: Part { at: x.at * 60.0 / a.bpm, ..x.clone() }, thumb: x.photo.as_deref().map(|p| self.thumb(&s.engine, p)) })
                .collect(),
            range: p.range,
            settings_kept: self.config.hold().settings == p.settings,
            settings: p.settings.clone(),
            issues,
            off: a.off.clone(),
            missing,
            bad,
        })
    }

    fn thumb(&self, e: &Engine, p: &Path) -> String {
        let mut g = self.thumbs.hold();
        g.entry(p.to_path_buf())
            .or_insert_with(|| e.pic(p).map_or(String::new(), |c| format!("data:image/png;base64,{}", base64(&c.resized(56, 56).png()))))
            .clone()
    }

    fn known(&self, e: &Engine) -> HashMap<String, Known> {
        let c = self.names.hold();
        e.hashes.iter().filter_map(|(p, h)| Some((p.clone(), names::get(&c, h).ok()??))).collect()
    }

    /// 작업을 고치고 화면을 다시 만듦. 그림을 못 여는 등 실패하면 고치지 않은 것으로 함
    fn change(&self, f: impl FnOnce(&mut Project)) -> Res<View> {
        let _one = self.building.hold();
        let (engine, mut p, known, old) = {
            let g = self.session.hold();
            let s = g.as_ref().ok_or(Issue::new("no_song"))?;
            (s.engine.clone(), s.project.clone(), s.known.clone(), s.project.clone())
        };
        f(&mut p);
        if p == old {
            return self.view();
        }
        let engine = if p.start == old.start { engine } else { Arc::new(engine.at(p.start)) };
        let table = engine.table(&p, &known);
        let renderer = Arc::new(engine.renderer(&p, &table)?);
        {
            let mut g = self.session.hold();
            let s = g.as_mut().ok_or(Issue::new("no_song"))?;
            s.undo.push(old);
            if s.undo.len() > 200 {
                s.undo.remove(0);
            }
            s.redo.clear();
            (s.engine, s.project, s.table, s.renderer) = (engine, p, table, renderer);
            s.version = self.version.fetch_add(1, Ordering::Relaxed);
            s.dirty = true;
        }
        self.view()
    }

    fn step_back(&self, back: bool) -> Res<View> {
        let _one = self.building.hold();
        let mut g = self.session.hold();
        let s = g.as_mut().ok_or(Issue::new("no_song"))?;
        let Some(p) = (if back { s.undo.pop() } else { s.redo.pop() }) else {
            drop(g);
            return self.view();
        };
        let now = std::mem::replace(&mut s.project, p);
        if now.start != s.project.start {
            s.engine = Arc::new(s.engine.at(s.project.start));
        }
        if back { s.redo.push(now) } else { s.undo.push(now) }
        s.table = s.engine.table(&s.project, &s.known);
        s.renderer = Arc::new(s.engine.renderer(&s.project, &s.table)?);
        s.version = self.version.fetch_add(1, Ordering::Relaxed);
        s.dirty = true;
        drop(g);
        self.view()
    }

    fn load(&self, h: &tauri::AppHandle, mut project: Project, file: Option<PathBuf>, dirty: bool) -> Res<View> {
        let _one = self.building.hold();
        let ff = self.ffmpeg()?;
        let send = h.clone();
        let engine =
            Engine::open(&ff, &project.package, &project.wav, &project.links, project.start, &move |a, b| drop(send.emit("loading", (a, b))))?;
        // 완성곡이 짧아졌으면 내보낼 구간도 그 안으로
        let end = engine.song_secs * engine.analysis.bpm / 60.0;
        project.range = project.range.map(|r| (r.0, r.1.min(end))).filter(|r| r.1 - r.0 > 0.1);
        let known = self.known(&engine);
        let table = engine.table(&project, &known);
        let renderer = engine.renderer(&project, &table)?;
        // 소리 장치가 없어도 나머지는 쓸 수 있게
        self.song.pause();
        self.sample.pause();
        if let Ok(pcm) = stereo(&ff, &project.wav, None, false) {
            let _ = self.song.load(pcm, 2, 44100);
        }
        let mut g = self.session.hold();
        *g = Some(Session {
            engine: Arc::new(engine),
            project,
            file: file.clone(),
            undo: vec![],
            redo: vec![],
            known,
            table,
            renderer: Arc::new(renderer),
            version: self.version.fetch_add(1, Ordering::Relaxed),
            dirty,
        });
        drop(g);
        if let Some(f) = file {
            self.remember_file(f);
        }
        self.view()
    }

    /// 그림을 앱 폴더에 두고 그 자리를 돌려줌
    fn keep(&self, b: &[u8], ext: &str) -> Res<PathBuf> {
        let dir = self.dir.join("covers");
        // 이름은 내용으로 정함 (FNV-1a)
        let h = b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
        let to = dir.join(format!("{h:016x}.{ext}"));
        let run = || -> std::io::Result<()> {
            std::fs::create_dir_all(&dir)?;
            // 쓰다가 꺼져 반만 남은 것이면 다시 씀
            if to.metadata().map_or(0, |m| m.len()) != b.len() as u64 {
                write_safe(&to, b)?;
            }
            Ok(())
        };
        run().map_err(|e| Issue::with("io", [e.to_string()]))?;
        Ok(to)
    }

    fn remember_file(&self, f: PathBuf) {
        let mut c = self.config.hold();
        c.recent.retain(|x| *x != f);
        c.recent.insert(0, f);
        c.recent.truncate(8);
        drop(c);
        self.save_config();
    }

    /// 제목, 아티스트, 라벨, 색, 커버를 저장소에 기억
    fn remember_name(&self, key: &str) {
        let mut g = self.session.hold();
        let Some(s) = g.as_mut() else { return };
        let Some(r) = s.table.iter().find(|r| r.key == key).cloned() else { return };
        let Some(h) = s.engine.hashes.get(&r.path) else { return };
        let mut k = s.known.get(&r.path).cloned().unwrap_or_default();
        let e = &r.edited;
        for (to, from) in [(&mut k.title, &e.title), (&mut k.artist, &e.artist), (&mut k.label, &e.label), (&mut k.color, &e.color)] {
            if let Some(v) = from {
                *to = v.clone();
            }
        }
        if let Some(v) = &e.cover {
            k.cover = Some(v.clone()).filter(|p| !p.as_os_str().is_empty());
        }
        if names::put(&self.names.hold(), h, &r.file, &k).is_ok() {
            s.known.insert(r.path, k);
        }
    }
}

/// 16비트 44.1kHz 스테레오로 풀기. part 는 (부터, 길이) 초
fn stereo(ff: &Path, file: &Path, part: Option<(f64, f64)>, reverse: bool) -> Res<Vec<i16>> {
    let mut c = audio::command(ff);
    c.args(["-v", "error", "-nostdin", "-i"]).arg(file);
    if let Some((a, n)) = part {
        c.args(["-ss", &format!("{a:.4}"), "-t", &format!("{n:.4}")]);
    }
    if reverse {
        c.args(["-af", "areverse"]);
    }
    let o = c
        .args(["-map", "0:a:0", "-ac", "2", "-ar", "44100", "-c:a", "pcm_s16le", "-f", "s16le", "-"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| Issue::with("io", [e.to_string()]))?;
    Ok(o.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

/// 무거운 일은 창이 멈추지 않게 다른 스레드에서
async fn heavy<T: Send + 'static>(app: &S<'_>, f: impl FnOnce(&App) -> Res<T> + Send + 'static) -> Res<T> {
    let a = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(&a)).await.unwrap_or_else(|e| Err(Issue::with("crash", [e.to_string()])))
}

#[derive(Serialize)]
struct Start {
    config: Config,
    ffmpeg: bool,
    /// 저장하지 않고 꺼진 작업의 곡 제목
    recovered: Option<Left>,
    os: &'static str,
}

#[derive(Serialize)]
struct Left {
    title: String,
    wav: PathBuf,
    package: PathBuf,
    /// 원본이 그 자리에 있는지
    has: (bool, bool),
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Autosave {
    file: Option<PathBuf>,
    project: Project,
}

#[tauri::command]
fn start(app: S<'_>) -> Start {
    let auto: Autosave = read_json(&app.recovered_path());
    let mut config = app.config.hold().clone();
    config.recent.retain(|p| p.is_file());
    Start {
        config,
        ffmpeg: app.ffmpeg().is_ok(),
        // 원본을 옮겼어도 고친 것은 살릴 수 있으므로 알림
        recovered: (!auto.project.wav.as_os_str().is_empty()).then(|| {
            let p = auto.project;
            Left {
                title: if p.title.is_empty() { p.wav.file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { p.title },
                has: (p.wav.is_file(), p.package.is_file()),
                wav: p.wav,
                package: p.package,
            }
        }),
        os: std::env::consts::OS,
    }
}

#[tauri::command]
fn set_lang(lang: String, app: S<'_>) {
    app.config.hold().lang = lang;
    app.save_config();
}

#[tauri::command]
fn set_ffmpeg(path: PathBuf, app: S<'_>) -> Res<()> {
    let ok = audio::command(&path).arg("-version").output().is_ok_and(|o| o.stdout.starts_with(b"ffmpeg"));
    if !ok {
        return Err(Issue::new("ffmpeg_missing"));
    }
    app.config.hold().ffmpeg = Some(path);
    app.save_config();
    Ok(())
}

#[tauri::command]
async fn new_song(wav: PathBuf, package: PathBuf, h: tauri::AppHandle, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let title = wav.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let (artist, settings) = {
            let c = a.config.hold();
            (c.artist.clone(), c.settings.clone().tidy())
        };
        a.load(&h, Project { wav, package, title, artist, settings, ..Default::default() }, None, true)
    })
    .await
}

#[tauri::command]
async fn open_project(path: PathBuf, h: tauri::AppHandle, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| a.load(&h, Project::load(&path)?, Some(path), false)).await
}

#[tauri::command]
async fn recover(wav: Option<PathBuf>, package: Option<PathBuf>, h: tauri::AppHandle, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let auto: Autosave = read_json(&a.recovered_path());
        let mut p = auto.project.tidy();
        p.wav = wav.unwrap_or(p.wav);
        p.package = package.unwrap_or(p.package);
        let v = a.load(&h, p, auto.file, true)?;
        // 열고 바로 꺼져도 남게, 이제는 자동 저장본으로
        let _ = std::fs::rename(a.recovered_path(), a.autosave_path());
        Ok(v)
    })
    .await
}

#[tauri::command]
fn drop_recovered(app: S<'_>) {
    let _ = std::fs::remove_file(app.recovered_path());
}

/// 원본을 다시 읽음. 고친 값은 그대로. 옮긴 파일을 새로 고를 수도 있음
#[tauri::command]
async fn reload(wav: Option<PathBuf>, package: Option<PathBuf>, h: tauri::AppHandle, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let (mut p, file, dirty) = {
            let g = a.session.hold();
            let s = g.as_ref().ok_or(Issue::new("no_song"))?;
            (s.project.clone(), s.file.clone(), s.dirty)
        };
        let dirty = dirty || wav.is_some() || package.is_some();
        p.wav = wav.unwrap_or(p.wav);
        p.package = package.unwrap_or(p.package);
        a.load(&h, p, file, dirty)
    })
    .await
}

/// 작업 파일은 있는데 wav 나 zip 이 옮겨졌을 때
#[tauri::command]
async fn open_moved(path: PathBuf, wav: Option<PathBuf>, package: Option<PathBuf>, h: tauri::AppHandle, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let mut p = Project::load(&path)?;
        p.wav = wav.unwrap_or(p.wav);
        p.package = package.unwrap_or(p.package);
        a.load(&h, p, Some(path), true)
    })
    .await
}

/// 작업 파일이 가리키는 원본이 그 자리에 있는지: (wav, zip)
#[tauri::command]
fn peek_project(path: PathBuf) -> Res<(PathBuf, bool, PathBuf, bool)> {
    let p = Project::load(&path)?;
    let (a, b) = (p.wav.is_file(), p.package.is_file());
    Ok((p.wav, a, p.package, b))
}

#[tauri::command]
async fn link_file(path: String, file: PathBuf, h: tauri::AppHandle, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let (mut p, f) = {
            let g = a.session.hold();
            let s = g.as_ref().ok_or(Issue::new("no_song"))?;
            (s.project.clone(), s.file.clone())
        };
        p.links.insert(path, file);
        a.load(&h, p, f, true)
    })
    .await
}

#[tauri::command]
fn view(app: S<'_>) -> Res<View> {
    app.view()
}

#[tauri::command]
async fn set_edits(edits: Vec<(String, Edit)>, order: Option<Vec<String>>, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let keys: Vec<String> = edits.iter().map(|x| x.0.clone()).collect();
        a.change(|p| {
            for (k, e) in edits {
                if e == Edit::default() { p.samples.remove(&k) } else { p.samples.insert(k, e) };
            }
            if let Some(o) = order {
                p.order = o;
            }
        })?;
        keys.iter().for_each(|k| a.remember_name(k));
        a.view()
    })
    .await
}

/// 고른 그림을 앱 폴더에 정사각형으로 베껴 두고 그 자리를 돌려줌. 원래 파일을 옮기거나 지워도 남게
#[tauri::command]
async fn keep_cover(path: PathBuf, app: S<'_>) -> Res<PathBuf> {
    heavy(&app, move |a| {
        let c = sampletrace_core::paint::Canvas::square(&path, COVER).ok_or_else(|| Issue::with("image_open", [path.display().to_string()]))?;
        a.keep(&c.png(), "png")
    })
    .await
}

/// 곡의 커버와 배경 그림은 그대로 베껴 둠. 원래 파일을 옮기거나 지워도 남게
#[tauri::command]
async fn keep_image(path: PathBuf, app: S<'_>) -> Res<PathBuf> {
    heavy(&app, move |a| {
        let bad = || Issue::with("image_open", [path.display().to_string()]);
        sampletrace_core::paint::open_image(&path).ok_or_else(bad)?;
        let ext: String = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        a.keep(&std::fs::read(&path).map_err(|_| bad())?, &ext)
    })
    .await
}

#[tauri::command]
async fn set_settings(settings: Settings, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let end = a.session.hold().as_ref().map_or(0.0, |s| s.engine.song_secs * s.engine.analysis.bpm / 60.0);
        a.change(|p| p.set(settings, end))
    })
    .await
}

/// 지금 설정을 새 곡의 처음 값으로
#[tauri::command]
fn keep_settings(app: S<'_>) -> Res<View> {
    let s = app.session.hold().as_ref().map(|s| s.project.settings.clone()).unwrap_or_default();
    app.config.hold().settings = s;
    app.save_config();
    app.view()
}

#[tauri::command]
fn set_small(small: bool, app: S<'_>) {
    app.config.hold().small = small;
    app.save_config();
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() { T[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

#[derive(Deserialize)]
struct SongPatch {
    title: String,
    artist: String,
    cover: Option<PathBuf>,
    background: BackChoice,
}

#[tauri::command]
async fn set_song(song: SongPatch, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        a.config.hold().artist = song.artist.clone();
        a.save_config();
        a.change(|p| {
            p.title = song.title;
            p.artist = song.artist;
            p.cover = song.cover;
            p.background = song.background;
        })
    })
    .await
}

/// 모두 초. 비우면 자동
#[tauri::command]
async fn set_pages(pages: Vec<f64>, marks: Vec<f64>, cuts: Vec<f64>, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let bpm = a.session.hold().as_ref().map_or(120.0, |s| s.engine.analysis.bpm);
        let beats = |v: Vec<f64>| {
            let mut b: Vec<f64> = v.iter().map(|t| (t * bpm / 60.0 * 1000.0).round() / 1000.0).collect();
            b.sort_by(f64::total_cmp);
            b.dedup();
            b
        };
        let (pages, marks, cuts) = (beats(pages), beats(marks), beats(cuts));
        a.change(|p| (p.pages, p.marks, p.cuts) = (pages, marks, cuts))
    })
    .await
}

/// 완성곡의 0초가 플레이리스트의 몇째 박인지. 비우면 자동
#[tauri::command]
async fn set_start(beat: Option<f64>, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| a.change(|p| p.start = beat.filter(|b| b.abs() < 1e5))).await
}

/// 합작 곡의 파트들. at 은 초
#[tauri::command]
async fn set_parts(parts: Vec<Part>, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| {
        let bpm = a.session.hold().as_ref().map_or(120.0, |s| s.engine.analysis.bpm);
        let beats = parts.into_iter().map(|p| Part { at: (p.at * bpm / 60.0 * 1000.0).round() / 1000.0, ..p }).collect();
        a.change(|p| p.set_parts(beats))
    })
    .await
}

/// 같은 곡이지만 따로 두기. 다시 묻지 않음
#[tauri::command]
async fn keep_apart(keys: Vec<String>, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| a.change(|p| p.apart.push(keys))).await
}

#[tauri::command]
async fn set_order(order: Vec<String>, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| a.change(|p| p.order = order)).await
}

/// 내보낼 구간 (박)
#[tauri::command]
async fn set_range(range: Option<(f64, f64)>, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| a.change(|p| p.range = range)).await
}

#[tauri::command]
async fn undo(back: bool, app: S<'_>) -> Res<View> {
    heavy(&app, move |a| a.step_back(back)).await
}

#[tauri::command]
fn save(path: Option<PathBuf>, app: S<'_>) -> Res<View> {
    let path = path.map(|p| with_ext(p, ".json", ".sampletrace.json"));
    let file = {
        let mut g = app.session.hold();
        let s = g.as_mut().ok_or(Issue::new("no_song"))?;
        let f = path.or(s.file.clone()).ok_or(Issue::new("no_file"))?;
        s.project.save(&f)?;
        s.file = Some(f.clone());
        s.dirty = false;
        f
    };
    let _ = std::fs::remove_file(app.autosave_path());
    app.remember_file(file);
    app.view()
}

/// 한 장. 픽셀은 RGBA 이고 half 면 절반 크기
#[tauri::command]
async fn frame(t: f64, half: bool, app: S<'_>) -> Result<Response, Issue> {
    let r = {
        let g = app.session.hold();
        g.as_ref().ok_or(Issue::new("no_song"))?.renderer.clone()
    };
    let px = tauri::async_runtime::spawn_blocking(move || {
        let c = r.frame_at(t);
        if half { shrink(&c.px, c.w, c.h) } else { c.px }
    })
    .await
    .map_err(|e| Issue::with("crash", [e.to_string()]))?;
    Ok(Response::new(px))
}

fn shrink(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut o = Vec::with_capacity(px.len() / 4);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let i = (y * w + x) * 4;
            for k in 0..4 {
                let s = px[i + k] as u16 + px[i + 4 + k] as u16 + px[i + w * 4 + k] as u16 + px[i + w * 4 + 4 + k] as u16;
                o.push((s / 4) as u8);
            }
        }
    }
    o
}

/// 완성곡의 크기 (n 칸)
#[tauri::command]
fn song_wave(app: S<'_>) -> Res<Vec<f32>> {
    let g = app.session.hold();
    Ok(g.as_ref().ok_or(Issue::new("no_song"))?.engine.song_fine.clone())
}

/// 원본 파일 전체의 파형 (원래 방향)과 쓰인 구간
#[derive(Serialize)]
struct Source {
    secs: f64,
    wave: Vec<f32>,
    used: Vec<(f64, f64)>,
}
#[tauri::command]
fn source_wave(key: String, n: usize, app: S<'_>) -> Res<Source> {
    let g = app.session.hold();
    let s = g.as_ref().ok_or(Issue::new("no_song"))?;
    let r = s.table.iter().find(|r| r.key == key).ok_or(Issue::new("no_song"))?;
    let p = s.engine.peaks(&r.path).ok_or_else(|| Issue::with("sample_missing", [r.file.clone()]))?;
    let m = s.engine.analysis.samples.iter().find(|x| x.path == r.path && x.reversed == r.reversed);
    let mut used: Vec<(f64, f64)> = m.map(|m| m.clips.iter().map(|c| (c.s0, c.s1)).collect()).unwrap_or_default();
    used.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in used {
        match out.last_mut() {
            Some(l) if a <= l.1 + 0.02 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    let n = n.clamp(10, 8000);
    let secs = p.secs();
    Ok(Source { secs, wave: p.cols(0.0, secs - 0.001, n), used: out })
}

/// 원본의 한 구간을 들려줌. 없으면 처음 쓰인 구간
#[tauri::command]
async fn listen(key: String, from: Option<f64>, app: S<'_>) -> Res<()> {
    heavy(&app, move |a| {
        let (ff, file, part, rev) = {
            let g = a.session.hold();
            let s = g.as_ref().ok_or(Issue::new("no_song"))?;
            let r = s.table.iter().find(|r| r.key == key).ok_or(Issue::new("no_song"))?;
            let f = s.engine.files.get(&r.path).ok_or_else(|| Issue::with("sample_missing", [r.file.clone()]))?.clone();
            let m = s.engine.analysis.samples.iter().find(|x| x.path == r.path && x.reversed == r.reversed);
            // 처음 나온 구간. 너무 짧으면 그 자리부터 조금 더
            let c = m.and_then(|m| m.clips.first()).map_or((0.0, 10.0), |c| (c.s0, (c.s1 - c.s0).clamp(2.0, 15.0)));
            (s.engine.ffmpeg.clone(), f, from.map_or(c, |t| (t.max(0.0), 10.0)), r.reversed && from.is_none())
        };
        a.song.pause();
        let pcm = stereo(&ff, &file, Some(part), rev)?;
        a.sample.load(pcm, 2, 44100).and_then(|_| a.sample.play()).map_err(|e| Issue::with("sound_device", [e]))
    })
    .await
}

#[derive(Serialize)]
struct Playing {
    song: player::Status,
    sample: player::Status,
}
#[tauri::command]
fn status(app: S<'_>) -> Playing {
    Playing { song: app.song.status(), sample: app.sample.status() }
}
#[tauri::command]
fn play(app: S<'_>) -> Res<()> {
    app.sample.pause();
    app.song.play().map_err(|e| Issue::with("sound_device", [e]))
}
#[tauri::command]
fn pause(app: S<'_>) {
    app.song.pause();
    app.sample.pause();
}
#[tauri::command]
fn seek(t: f64, app: S<'_>) {
    app.song.seek_ms((t.max(0.0) * 1000.0) as u64);
}

#[tauri::command]
fn free_path(path: PathBuf) -> PathBuf {
    free_name(&path, ".mp4")
}

#[derive(Serialize)]
struct Made {
    path: PathBuf,
    took: f64,
}

#[tauri::command]
async fn export(path: PathBuf, from: Option<f64>, to: Option<f64>, h: tauri::AppHandle, app: S<'_>) -> Res<Made> {
    let path = with_ext(path, ".mp4", ".mp4");
    if app.exporting.swap(true, Ordering::SeqCst) {
        return Err(Issue::new("export_busy"));
    }
    app.cancel.store(false, Ordering::SeqCst);
    let r = heavy(&app, move |a| {
        let (r, wav, same) = {
            let g = a.session.hold();
            let s = g.as_ref().ok_or(Issue::new("no_song"))?;
            (s.renderer.clone(), s.engine.wav.clone(), s.engine.same_song())
        };
        // 연 뒤에 다시 뽑거나 옮긴 완성곡이면 화면과 소리가 어긋난 영상이 되므로 멈춤
        if !wav.is_file() {
            return Err(Issue::with("song_gone", [wav.display().to_string()]));
        }
        if !same {
            return Err(Issue::new("song_changed"));
        }
        // 원본을 덮어쓰지 않게
        if path == wav {
            return Err(Issue::with("export_failed", [path.display().to_string()]));
        }
        let n = r.scene.frames;
        let at = |t: Option<f64>, d: usize| t.map_or(d, |t| ((t * FPS).round() as usize).min(n));
        let crf = if a.config.hold().small { 25 } else { 18 };
        let t0 = std::time::Instant::now();
        let last = Mutex::new(std::time::Instant::now());
        let path = export_mp4(&r, &a.ffmpeg()?, &wav, &path, at(from, 0)..at(to, n), crf, &a.cancel, &|d, all| {
            let mut l = last.hold();
            if d == all || l.elapsed().as_millis() > 100 {
                *l = std::time::Instant::now();
                let _ = h.emit("exporting", (d, all, t0.elapsed().as_secs_f64()));
            }
        })?;
        Ok(Made { path, took: t0.elapsed().as_secs_f64() })
    })
    .await;
    app.exporting.store(false, Ordering::SeqCst);
    r
}
#[tauri::command]
fn cancel_export(app: S<'_>) {
    app.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn show_file(path: PathBuf) {
    let _ = tauri_plugin_opener::reveal_item_in_dir(path);
}

/// 작업을 닫고 첫 화면으로. 저장할지는 화면이 먼저 물음
#[tauri::command]
fn close_song(app: S<'_>) {
    app.song.pause();
    app.sample.pause();
    let _one = app.building.hold();
    // 창 제목이나 자동 저장이 기다리지 않게, 큰 것은 잠금을 푼 뒤에 버림
    let old = app.session.hold().take();
    drop(old);
    app.thumbs.hold().clear();
    let _ = std::fs::remove_file(app.autosave_path());
}

/// 화면이 저장할지 묻고 나서 부름
#[tauri::command]
async fn close_now(discard: bool, h: tauri::AppHandle, app: S<'_>) -> Res<()> {
    app.cancel.store(true, Ordering::SeqCst);
    // 내보내던 것이 있으면 ffmpeg 가 꺼지고 만들다 만 파일이 지워질 때까지
    let _ = heavy(&app, |a| {
        for _ in 0..100 {
            if !a.exporting.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Ok(())
    })
    .await;
    if discard {
        let _ = std::fs::remove_file(app.autosave_path());
    }
    // 풀어 둔 임시 파일이 지워지게 먼저 놓음
    *app.session.hold() = None;
    h.exit(0);
    Ok(())
}

fn autosave(app: Arc<App>) {
    let mut last = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(10));
        let out = {
            let g = app.session.hold();
            match g.as_ref() {
                Some(s) if s.dirty && s.version != last => {
                    last = s.version;
                    Some(Autosave { file: s.file.clone(), project: s.project.clone() })
                }
                _ => None,
            }
        };
        if let Some(a) = out {
            // 그 사이에 작업을 닫았으면 남기지 않음
            let _one = app.building.hold();
            if app.session.hold().is_none() {
                continue;
            }
            // 쓰지 못했으면 (자리가 모자란 때 등) 다음에 다시
            if serde_json::to_vec(&a).is_ok_and(|b| write_safe(&app.autosave_path(), &b).is_err()) {
                last = 0;
            }
        }
    }
}

/// 화면이 작거나 배율이 커서 창이 화면 밖으로 나가면 줄이고, 그래도 넘치면 안의 것도 함께 줄임
fn fit_window(w: &tauri::WebviewWindow) {
    const MIN: (f64, f64) = (1100.0, 660.0);
    let Ok(Some(m)) = w.current_monitor().map(|m| m.or(w.primary_monitor().ok().flatten())) else { return };
    let k = m.scale_factor();
    let area = m.work_area().size.to_logical::<f64>(k);
    // 창 테두리와 제목 줄
    let (aw, ah) = (area.width - 16.0, area.height - 40.0);
    if aw >= 1440.0 && ah >= 900.0 || aw < 200.0 || ah < 200.0 {
        return;
    }
    let zoom = (aw / MIN.0).min(ah / MIN.1).min(1.0);
    if zoom < 1.0 {
        let _ = w.set_min_size(Some(tauri::LogicalSize::new(MIN.0 * zoom, MIN.1 * zoom)));
        let _ = w.set_zoom(zoom);
    }
    let (nw, nh) = (aw.min(1440.0), ah.min(900.0));
    let _ = w.set_size(tauri::LogicalSize::new(nw, nh));
    let at = m.work_area().position;
    let _ = w.set_position(tauri::PhysicalPosition::new(at.x + ((area.width - nw - 16.0) / 2.0 * k) as i32, at.y + ((ah - nh) / 2.0 * k) as i32));
}

/// 창을 띄울 수 없을 때 알림. 조용히 꺼지면 왜 안 켜지는지 알 수 없으므로
#[cfg(windows)]
fn alarm(ko: &str, ja: &str, en: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h: isize, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        let text = match GetUserDefaultUILanguage() & 0x3ff {
            0x12 => ko,
            0x11 => ja,
            _ => en,
        };
        MessageBoxW(0, wide(text).as_ptr(), wide("SampleTrace").as_ptr(), 0x10);
    }
}
#[cfg(not(windows))]
fn alarm(ko: &str, _: &str, en: &str) {
    eprintln!("{ko}\n{en}");
}

fn main() {
    // 리눅스: NVIDIA 그래픽과 Wayland 에서 창이 하얗게 비는 WebKitGTK 문제를 피함
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    let r = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // 닫기 전에 저장할지 화면이 물음
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                let app = w.state::<Arc<App>>();
                let busy = app.exporting.load(Ordering::SeqCst);
                if busy || app.session.try_lock().is_ok_and(|s| s.as_ref().is_some_and(|s| s.dirty)) {
                    api.prevent_close();
                    let _ = w.emit("ask-close", busy);
                } else {
                    app.cancel.store(true, Ordering::SeqCst);
                    if let Ok(mut s) = app.session.try_lock() {
                        *s = None;
                    }
                }
            }
        })
        .setup(|app| {
            Temp::sweep();
            // 윈도우 %APPDATA%\SampleTrace, 리눅스 ~/.local/share/SampleTrace
            let dir = app.path().data_dir().unwrap_or_else(|_| PathBuf::from(".")).join("SampleTrace");
            std::fs::create_dir_all(&dir)?;
            let _ = std::fs::rename(dir.join("autosave.json"), dir.join("recovered.json"));
            // 이름 저장소를 못 쓰면 이번에는 기억하지 않고 켬
            let names = names::open_or_renew(&dir.join("names.db")).or_else(|_| names::open(Path::new(":memory:")))?;
            let state = Arc::new(App {
                config: Mutex::new(read_json(&dir.join("config.json"))),
                dir,
                names: Mutex::new(names),
                thumbs: Default::default(),
                session: Mutex::new(None),
                building: Mutex::new(()),
                song: player::Player::start(),
                sample: player::Player::start(),
                cancel: AtomicBool::new(false),
                exporting: AtomicBool::new(false),
                version: AtomicU64::new(1),
            });
            app.manage(state.clone());
            if let Some(w) = app.get_webview_window("main") {
                fit_window(&w);
            }
            std::thread::spawn(move || autosave(state));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            start, set_lang, set_ffmpeg, new_song, open_project, recover, drop_recovered, reload, open_moved, peek_project,
            link_file, view, set_edits, set_song, set_pages, set_settings, keep_settings, set_small, keep_cover, keep_apart, set_parts, set_start, set_order, set_range, undo, save, frame, song_wave, source_wave,
            listen, status, play, pause, seek, export, free_path, keep_image, cancel_export, show_file, close_now, close_song
        ])
        .run(tauri::generate_context!());
    if let Err(e) = r {
        alarm(&format!("창을 열지 못했습니다.\n{e}"), &format!("ウィンドウを開けませんでした。\n{e}"), &format!("Could not open the window.\n{e}"));
    }
}

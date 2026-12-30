//! 곡 하나의 작업 (json). 자동으로 찾은 값은 저장하지 않고 사람이 고친 값만 둡니다.
//! 그래서 다시 분석해도 고친 값이 남습니다.

use crate::analyze::{Analysis, PatternUse, Sample};
use crate::flp::Flp;
use crate::paint::{open_image, Canvas};
use crate::render::{Background, Display, photo_size, Look, PartLook};
use crate::scene::{pieces, Face, Frame, FileSpec, Peaks, Place, RowSpec, SceneSpec};
use crate::Issue;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 2: 첫 박 표시, 설정, 샘플 커버 (0.1.1). 3: 아티스트 파트 (0.1.4). 4: 시작 자리 (0.1.6)
pub const FORMAT: u32 = 4;
/// 이보다 먼 박은 없는 것으로 봄 (200 BPM 으로 8시간)
const FAR: f64 = 1e5;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Project {
    pub format: u32,
    pub wav: PathBuf,
    pub package: PathBuf,
    pub title: String,
    pub artist: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<PathBuf>,
    pub background: BackChoice,
    /// zip 에서 찾지 못해 직접 고른 파일: 샘플 경로 → 이 컴퓨터의 파일
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub links: BTreeMap<String, PathBuf>,
    /// 완성곡의 0초가 플레이리스트의 몇째 박인지. None 이면 자동. 아래의 박들은 모두 완성곡의 0초부터 셈
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    /// 화면을 넘기는 곳 (박). 비어 있으면 자동
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<f64>,
    /// 그 가운데 '첫 박'으로 정한 곳 (박). 앞을 옮겨도 여기부터는 따라 움직이지 않음
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<f64>,
    /// 구간의 첫 박들 (박). 화면 길이를 바꿔도 여기서부터 다시 셈
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<f64>,
    #[serde(skip_serializing_if = "Settings::is_default")]
    pub settings: Settings,
    /// 샘플(`key`) 마다 고친 값
    pub samples: BTreeMap<String, Edit>,
    /// 표와 영상의 줄 순서 (`key`). 여기 없는 것은 뒤에 많이 쓰인 순서로
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// 같은 곡으로 보이지만 따로 두기로 한 샘플들 (`key`). 다시 묻지 않음
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apart: Vec<Vec<String>>,
    /// 합작 곡에서 파트마다의 아티스트. 비어 있으면 곡의 아티스트 하나
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    /// 구간 내보내기 (박)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<(f64, f64)>,
}

/// 아티스트 한 명의 파트. 다음 파트 앞까지
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Part {
    /// 시작하는 곳 (박)
    pub at: f64,
    /// 비어 있으면 곡의 아티스트
    pub artist: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo: Option<PathBuf>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum BackChoice {
    #[default]
    Plain,
    Image(PathBuf),
    Stops(Vec<(f32, [u8; 3])>),
}

/// 작업마다의 설정. 처음 값은 0.1.0 의 모양과 같음
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// 한 화면의 마디 수: 4, 8, 16
    pub bars: usize,
    /// 영상 크기
    pub width: usize,
    pub height: usize,
    pub show_pitch: bool,
    pub show_bpm: bool,
    pub show_label: bool,
    pub show_reverse: bool,
    pub show_covers: bool,
    /// 파트별 프로필 사진을 제목 왼쪽에 크게. 아니면 이름 옆에 작게
    pub big_photo: bool,
    /// 소리가 끝난 뒤 줄이 남는 박
    pub stay: f64,
    /// 이보다 짧은 샘플은 처음에 꺼 둠 (초)
    pub short: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            bars: 8,
            width: 1080,
            height: 1350,
            show_pitch: true,
            show_bpm: true,
            show_label: true,
            show_reverse: true,
            show_covers: true,
            big_photo: false,
            stay: 0.0,
            short: 3.0,
        }
    }
}
impl Settings {
    fn is_default(&self) -> bool {
        *self == Settings::default()
    }
    /// 손으로 고친 파일 때문에 그리다 멈추지 않게
    pub fn tidy(mut self) -> Settings {
        let d = Settings::default();
        if ![4, 8, 16].contains(&self.bars) {
            self.bars = d.bars;
        }
        if !SIZES.contains(&(self.width, self.height)) {
            (self.width, self.height) = (d.width, d.height);
        }
        self.stay = if self.stay.is_finite() { self.stay.clamp(0.0, 32.0) } else { d.stay };
        self.short = if self.short.is_finite() { self.short.clamp(0.0, 60.0) } else { d.short };
        self
    }
    fn frame(&self) -> Frame {
        Frame { w: self.width, h: self.height }
    }
}
/// 고를 수 있는 영상 크기
pub const SIZES: [(usize, usize); 4] = [(1080, 1350), (1080, 1080), (1080, 1920), (1920, 1080)];

/// 고친 값. None 은 자동
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Edit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// (이 초부터, 라벨). 원래 방향의 원본 시간. 첫 값의 앞은 label
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_cuts: Option<Vec<(f64, String)>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// 센트
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<bool>,
    /// 같은 번호끼리 한 줄로 묶음
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    /// 대사 묶음: 자주 쓰는 것은 한 줄에 모으고 가끔 나오는 것은 그때만 크게
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voices: Option<bool>,
    /// 샘플의 커버 그림
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<PathBuf>,
}

/// 표에 보이는 값 (자동과 고친 값을 합친 것)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RowView {
    pub key: String,
    pub file: String,
    pub path: String,
    pub reversed: bool,
    pub show: bool,
    pub title: String,
    pub artist: String,
    pub label: String,
    pub label_cuts: Vec<(f64, String)>,
    pub color: String,
    pub pitch: i32,
    pub bpm: Option<f64>,
    pub song_bpm: f64,
    pub bottom: bool,
    pub group: Option<u32>,
    pub voices: bool,
    pub cover: Option<PathBuf>,
    pub length: Option<f64>,
    pub first: f64,
    pub secs: f64,
    pub clips: usize,
    pub muted: usize,
    /// 피아노롤 패턴. 파일 칸에는 악기 이름을 적음
    pub midi: bool,
    pub edited: Edit,
}

/// 프로젝트 안에서 샘플을 가리키는 이름
pub fn key(s: &Sample) -> String {
    if s.reversed { format!("{}|R", s.path) } else { s.path.clone() }
}

/// 패턴의 이름. 샘플 경로와 겹치지 않음
pub fn pattern_key(p: &PatternUse) -> String {
    format!("pattern:{}", p.id)
}

/// 이름 저장소에서 온 값. 자동 값보다 앞서고 고친 값보다 뒤
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub title: String,
    pub artist: String,
    pub label: String,
    pub color: String,
    pub cover: Option<PathBuf>,
}

const PALETTE: [&str; 16] = [
    "2447B8", "C2183F", "0E7F86", "C75A00", "7A35C4", "1E7A3A", "B0459A", "8A6A00", "A3361B", "2C6FE0", "D6337C",
    "4B2A86", "10806A", "6E4A2A", "5A7A12", "55779A",
];

/// 파일명에서 짐작한 라벨
pub fn guess_label(file: &str) -> &'static str {
    let f = file.to_lowercase();
    if f.contains("instrumental") || f.contains("(inst") || f.contains("_inst") || f.contains(" inst.") {
        "INST."
    } else if f.contains("vocal") || f.contains("acapella") || f.contains("a cappella") {
        "VOCALS"
    } else {
        "FULL MIX"
    }
}

fn rgb(s: &str) -> [u8; 3] {
    crate::paint::hex(s).map(|v| v as u8)
}

impl Project {
    pub fn load(p: &Path) -> Result<Project, Issue> {
        let err = |e: String| Issue::with("project_open", [e]);
        let s = std::fs::read_to_string(p).map_err(|e| err(e.to_string()))?;
        let o: Project = serde_json::from_str(&s).map_err(|e| err(e.to_string()))?;
        if o.format > FORMAT {
            return Err(Issue::with("project_newer", [o.format.to_string()]));
        }
        // 다른 프로그램의 json
        if o.wav.as_os_str().is_empty() || o.package.as_os_str().is_empty() {
            return Err(Issue::new("project_not_ours"));
        }
        Ok(o.tidy())
    }

    /// 손으로 고쳤거나 망가진 값 때문에 멈추지 않게. 자리는 모두 박이고, 있을 수 없는 자리는 버림
    pub fn tidy(mut self) -> Project {
        let ok = |b: f64| (0.0..FAR).contains(&b);
        for v in [&mut self.pages, &mut self.marks, &mut self.cuts] {
            v.retain(|b| ok(*b));
            v.sort_by(f64::total_cmp);
        }
        self.settings = self.settings.tidy();
        self.start = self.start.filter(|b| b.abs() < FAR);
        self.range = self.range.filter(|r| ok(r.0) && ok(r.1) && r.0 < r.1);
        for e in self.samples.values_mut() {
            e.bpm = e.bpm.filter(|b| (1.0..10_000.0).contains(b));
            e.pitch = e.pitch.filter(|p| p.abs() < 100_000);
            if let Some(c) = &mut e.label_cuts {
                c.retain(|x| (0.0..1e6).contains(&x.0));
                c.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
        }
        let parts = std::mem::take(&mut self.parts);
        self.set_parts(parts);
        self
    }

    /// 차례대로 놓고 같은 자리는 하나만. 첫 파트는 늘 곡의 처음부터
    pub fn set_parts(&mut self, mut v: Vec<Part>) {
        v.retain(|p| p.at.abs() < FAR);
        v.sort_by(|a, b| a.at.total_cmp(&b.at));
        v.dedup_by(|b, a| (b.at - a.at).abs() < 1e-3);
        if let Some(p) = v.first_mut() {
            p.at = 0.0;
        }
        self.parts = v;
    }

    /// 설정을 바꿈. 화면 길이가 달라지면 손으로 정한 첫 박은 두고 그 사이만 다시 나눔
    pub fn set(&mut self, s: Settings, end: f64) {
        let s = s.tidy();
        if !self.pages.is_empty() {
            if s.bars != self.settings.bars {
                let known: Vec<f64> = self.marks.iter().chain(&self.cuts).copied().collect();
                self.cuts = crate::pages::starts(&self.pages, &known, self.settings.bars);
                self.pages = crate::pages::fill(&self.cuts, end, s.bars);
            }
        }
        self.settings = s;
    }

    pub fn save(&self, p: &Path) -> Result<(), Issue> {
        let mut o = self.clone();
        // 새로 생긴 것을 쓰지 않으면 앞 판에서도 열리게
        o.format = if o.start.is_some() { 4 } else if !o.parts.is_empty() { 3 } else { 2 };
        o.samples.retain(|_, e| *e != Edit::default());
        let run = || -> std::io::Result<()> { crate::write_safe(p, &serde_json::to_vec_pretty(&o)?) };
        run().map_err(|e| Issue::with("project_save", [e.to_string()]))
    }

    /// 표
    pub fn table(&self, a: &Analysis, known: &HashMap<String, Known>) -> Vec<RowView> {
        let mut used: Vec<String> = vec![];
        let mut out: Vec<RowView> = vec![];
        enum Of<'a> {
            Sample(&'a Sample),
            Pattern(&'a PatternUse),
        }
        let mut list: Vec<(String, Of)> = a.samples.iter().filter(|s| !s.clips.is_empty()).map(|s| (key(s), Of::Sample(s))).collect();
        list.extend(a.patterns.iter().map(|p| (pattern_key(p), Of::Pattern(p))));
        list.sort_by_key(|(k, _)| self.order.iter().position(|o| o == k).unwrap_or(usize::MAX));
        for (k, s) in list {
            let e = self.samples.get(&k).cloned().unwrap_or_default();
            let kn = match s {
                Of::Sample(s) => known.get(&s.path),
                Of::Pattern(_) => None,
            };
            let or = |v: &Option<String>, f: fn(&Known) -> &String, d: &str| {
                v.clone().or_else(|| kn.map(f).filter(|x| !x.is_empty()).cloned()).unwrap_or_else(|| d.to_string())
            };
            let show = e.show.unwrap_or_else(|| match s {
                Of::Sample(s) => {
                    let longest = s.clips.iter().map(|c| c.t1 - c.t0).fold(0.0, f64::max);
                    s.length.unwrap_or(longest) >= self.settings.short
                }
                // 패턴은 고른 것만
                Of::Pattern(_) => false,
            });
            let mut color = or(&e.color, |k| &k.color, "");
            if color.is_empty() {
                color = PALETTE
                    .iter()
                    .find(|c| !used.iter().any(|u| u == *c))
                    .unwrap_or(&PALETTE[out.len() % PALETTE.len()])
                    .to_string();
            }
            if show {
                used.push(color.clone());
            }
            let s = match s {
                Of::Sample(s) => s,
                Of::Pattern(p) => {
                    out.push(RowView {
                        file: p.channels.join(", "),
                        path: String::new(),
                        reversed: false,
                        show,
                        title: or(&e.title, |k| &k.title, &p.name),
                        artist: or(&e.artist, |k| &k.artist, ""),
                        label: or(&e.label, |k| &k.label, "MIDI"),
                        label_cuts: vec![],
                        color,
                        pitch: 0,
                        bpm: None,
                        song_bpm: a.bpm,
                        bottom: false,
                        group: e.group,
                        voices: false,
                        cover: e.cover.clone().filter(|p| !p.as_os_str().is_empty()),
                        length: None,
                        first: p.first,
                        secs: p.secs,
                        clips: p.placed,
                        muted: p.muted,
                        midi: true,
                        key: k,
                        edited: e,
                    });
                    continue;
                }
            };
            let (title, artist) = crate::tidy::title(&s.path);
            let auto_bpm = s.tempos.first().map(|t| t.orig);
            out.push(RowView {
                file: s.file.clone(),
                path: s.path.clone(),
                reversed: s.reversed,
                show,
                title: or(&e.title, |k| &k.title, &title),
                artist: or(&e.artist, |k| &k.artist, &artist),
                label: or(&e.label, |k| &k.label, if e.voices == Some(true) { "VOICE" } else { guess_label(&s.file) }),
                label_cuts: e.label_cuts.clone().unwrap_or_default(),
                color,
                pitch: e.pitch.unwrap_or(s.pitch),
                bpm: e.bpm.or(auto_bpm),
                song_bpm: s.tempos.first().map_or(a.bpm, |t| t.song),
                bottom: e.bottom.unwrap_or(false),
                group: e.group,
                voices: e.voices.unwrap_or(false),
                // 빈 경로는 기억해 둔 커버를 쓰지 않겠다는 뜻
                cover: e.cover.clone().or_else(|| kn.and_then(|k| k.cover.clone())).filter(|p| !p.as_os_str().is_empty()),
                length: s.length,
                first: s.first,
                secs: s.secs,
                clips: s.clips.len(),
                muted: s.muted,
                midi: false,
                key: k,
                edited: e,
            });
        }
        // 줄 순서를 고친 적이 없으면 같은 곡끼리 나란히
        if self.order.is_empty() {
            let mut rest = out;
            out = vec![];
            while !rest.is_empty() {
                let mut team = vec![rest.remove(0)];
                let mut i = 0;
                while i < rest.len() {
                    if team.iter().any(|x| same_song(a, x, &rest[i])) {
                        team.push(rest.remove(i));
                        i = 0;
                    } else {
                        i += 1;
                    }
                }
                out.append(&mut team);
            }
        }
        out
    }

    /// 한 줄로 합칠지 물어볼 샘플들 (`key`). 합치면 파형을 더해 그리므로 원본의 시간이 같은 것만
    pub fn offers(&self, a: &Analysis, table: &[RowView]) -> Vec<Vec<String>> {
        let mut out: Vec<Vec<String>> = vec![];
        let mut left: Vec<&RowView> = table.iter().filter(|v| v.show && !v.midi && !v.bottom && !v.voices).collect();
        while !left.is_empty() {
            let mut team = vec![left.remove(0)];
            let mut i = 0;
            while i < left.len() {
                if team.iter().any(|x| can_join(a, x, left[i])) {
                    team.push(left.remove(i));
                    i = 0;
                } else {
                    i += 1;
                }
            }
            let joined = team[0].group.is_some() && team.iter().all(|x| x.group == team[0].group);
            let keys: Vec<String> = team.iter().map(|x| x.key.clone()).collect();
            if team.len() > 1 && !joined && !self.apart.iter().any(|p| keys.iter().all(|k| p.contains(k))) {
                out.push(keys);
            }
        }
        out
    }

    /// 화면을 넘기는 곳 (초). secs 는 완성곡의 길이
    pub fn page_secs(&self, a: &Analysis, secs: f64) -> Vec<f64> {
        let auto = if self.pages.is_empty() { crate::pages::guess(a, secs, self.settings.bars).pages } else { vec![] };
        let mut v: Vec<f64> = self.pages.iter().chain(&auto).map(|b| b * 60.0 / a.bpm).collect();
        v.sort_by(f64::total_cmp);
        if v[0] > 1e-6 {
            v.insert(0, 0.0);
        }
        v.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        v
    }

    /// 그릴 것을 만듭니다. 파형이 없는 샘플은 빠집니다
    pub fn scene(&self, flp: &Flp, a: &Analysis, table: &[RowView], secs: f64, sounds: &dyn Fn(&[&RowView]) -> Option<Arc<Peaks>>, pics: &dyn Fn(&Path) -> Option<Arc<Canvas>>) -> SceneSpec {
        let mut rows: Vec<RowSpec> = vec![];
        let mut done: Vec<&str> = vec![];
        for v in table.iter().filter(|v| v.show) {
            if done.contains(&v.key.as_str()) {
                continue;
            }
            // 묶인 것은 표에서 가장 위에 있는 것의 이름과 색을 씀
            let team: Vec<&RowView> = match v.group {
                Some(g) if !v.bottom && !v.voices => {
                    table.iter().filter(|x| x.show && x.group == Some(g) && x.midi == v.midi && x.reversed == v.reversed && !x.bottom && !x.voices).collect()
                }
                _ => vec![v],
            };
            done.extend(team.iter().map(|x| x.key.as_str()));
            if v.midi {
                rows.extend(midi_row(a, &team, pics));
                continue;
            }
            let Some(peaks) = sounds(&team) else { continue };
            let face = Face {
                title: v.title.clone(),
                artist: v.artist.clone(),
                label: v.label.clone(),
                label_ranges: ranges(v, peaks.secs()),
                color: rgb(&v.color),
                cover: v.cover.as_deref().and_then(pics),
            };
            let files = team
                .iter()
                .filter_map(|x| {
                    let peaks = if team.len() > 1 { sounds(&[x])? } else { peaks.clone() };
                    Some(FileSpec { face: face.clone(), pieces: pieces(flp, &x.path, None, x.reversed), peaks })
                })
                .collect::<Vec<_>>();
            rows.push(RowSpec {
                reversed: v.reversed,
                place: if v.voices { Place::Voices } else if v.bottom { Place::Bottom } else { Place::Center },
                meta: !v.bottom && !v.voices && v.label != "VOICE",
                pitch: v.edited.pitch,
                orig_bpm: v.edited.bpm,
                stems: (files.len() > 1).then_some(peaks),
                files,
                notes: vec![],
                spans: vec![],
            });
        }
        SceneSpec { bpm: a.bpm, secs, pages: self.page_secs(a, secs), rows, bars: self.settings.bars, stay: self.settings.stay, frame: self.settings.frame() }
    }

    /// 옮기거나 지워서 열 수 없는 그림들
    pub fn lost(&self, table: &[RowView], pics: &dyn Fn(&Path) -> Option<Arc<Canvas>>) -> Vec<PathBuf> {
        let back = if let BackChoice::Image(p) = &self.background { Some(p) } else { None };
        let rows = table.iter().filter(|r| r.show).filter_map(|r| r.cover.as_ref());
        let mut out: Vec<PathBuf> = vec![];
        for p in self.cover.iter().chain(back).chain(self.parts.iter().filter_map(|p| p.photo.as_ref())).chain(rows) {
            if !out.contains(p) && pics(p).is_none() {
                out.push(p.clone());
            }
        }
        out
    }

    /// 영상에 쓸 수 없어 빠지는 글자들 (그림 글자 등)
    pub fn unwritable(&self, table: &[RowView]) -> String {
        let mut out = vec![];
        let song = [&self.title, &self.artist].into_iter().chain(self.parts.iter().map(|p| &p.artist));
        let rows = table.iter().filter(|r| r.show).flat_map(|r| [&r.title, &r.artist, &r.label].into_iter().chain(r.label_cuts.iter().map(|c| &c.1)));
        for c in song.chain(rows).flat_map(|s| crate::paint::missing(s)) {
            if !out.contains(&c) {
                out.push(c);
            }
        }
        out.into_iter().collect()
    }

    pub fn look(&self, song: Vec<f32>, bpm: f64, pics: &dyn Fn(&Path) -> Option<Arc<Canvas>>) -> Look {
        // 열 수 없는 그림(옮기거나 지운 파일)은 없는 것처럼 그림. 알리는 일은 `lost` 가 함
        let open = |p: &Path| open_image(p).map(|i| image::DynamicImage::ImageRgba8(i).to_rgb8());
        let cover = match self.cover.as_deref().and_then(open) {
            None => None,
            Some(i) => {
                let n = i.width().min(i.height());
                let i = image::imageops::crop_imm(&i, (i.width() - n) / 2, (i.height() - n) / 2, n, n).to_image();
                let i = image::imageops::resize(&i, 104, 104, image::imageops::FilterType::Lanczos3);
                let px = i.pixels().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
                Some(Canvas { w: 104, h: 104, px })
            }
        };
        let background = match &self.background {
            BackChoice::Plain => Background::Plain,
            BackChoice::Stops(s) => Background::Stops(s.clone()),
            BackChoice::Image(p) => open(p).map_or(Background::Plain, |i| Background::Stops(image_stops(&i))),
        };
        let t = &self.settings;
        let display = Display { pitch: t.show_pitch, bpm: t.show_bpm, label: t.show_label, reverse: t.show_reverse, cover: t.show_covers };
        let size = photo_size(t.big_photo);
        let parts = self
            .parts
            .iter()
            .map(|p| PartLook {
                t: p.at * 60.0 / bpm,
                artist: if p.artist.is_empty() { self.artist.clone() } else { p.artist.clone() },
                photo: p.photo.as_deref().and_then(pics).map(|c| c.resized(size, size)),
            })
            .collect();
        Look { title: self.title.clone(), artist: self.artist.clone(), cover, background, song, display, parts, big_photo: t.big_photo }
    }
}

fn split_files(a: &Analysis, x: &RowView, y: &RowView) -> bool {
    a.stems.iter().any(|&(i, j)| {
        let (i, j) = (key(&a.samples[i]), key(&a.samples[j]));
        (i == x.key && j == y.key) || (i == y.key && j == x.key)
    })
}

/// 같은 곡에서 온 샘플로 보이는지: 제목이 같거나, 한 곡을 나눈 파일이거나
fn same_song(a: &Analysis, x: &RowView, y: &RowView) -> bool {
    if x.midi || y.midi {
        return false;
    }
    let (t, u) = (crate::tidy::same_key(&x.title), crate::tidy::same_key(&y.title));
    // 아티스트가 둘 다 적혀 있고 다르면 제목만 같은 다른 곡
    let other = !x.artist.is_empty() && !y.artist.is_empty() && crate::tidy::same_key(&x.artist) != crate::tidy::same_key(&y.artist);
    (!t.is_empty() && t == u && !other) || split_files(a, x, y)
}

fn can_join(a: &Analysis, x: &RowView, y: &RowView) -> bool {
    let long = |v: &RowView| v.length.unwrap_or(f64::NAN);
    x.reversed == y.reversed && (split_files(a, x, y) || (same_song(a, x, y) && (long(x) - long(y)).abs() < 0.5))
}

/// 피아노롤 한 줄. 합친 패턴은 이름을 함께 쓰고 음의 색은 저마다
fn midi_row(a: &Analysis, team: &[&RowView], pics: &dyn Fn(&Path) -> Option<Arc<Canvas>>) -> Option<RowSpec> {
    let v = team.first()?;
    let (mut files, mut notes, mut spans) = (vec![], vec![], vec![]);
    for (i, x) in team.iter().enumerate() {
        let face = Face {
            title: v.title.clone(),
            artist: v.artist.clone(),
            label: v.label.clone(),
            label_ranges: vec![],
            color: rgb(&x.color),
            cover: v.cover.as_deref().and_then(pics),
        };
        files.push(FileSpec { face, pieces: vec![], peaks: Default::default() });
        if let Some(p) = a.patterns.iter().find(|p| pattern_key(p) == x.key) {
            notes.extend(p.notes.iter().map(|n| (*n, i)));
            spans.extend(p.spans.iter().map(|s| (s.0, s.1, i)));
        }
    }
    notes.sort_by(|a, b| a.0.t0.total_cmp(&b.0.t0));
    Some(RowSpec { reversed: false, place: Place::Midi, meta: false, pitch: None, orig_bpm: None, files, stems: None, notes, spans })
}

/// 라벨 구간을 재생되는 소리 기준으로
fn ranges(v: &RowView, len: f64) -> Vec<(f64, f64, String)> {
    let mut c = v.label_cuts.clone();
    c.sort_by(|a, b| a.0.total_cmp(&b.0));
    (0..c.len())
        .map(|i| {
            let (a, b) = (c[i].0, c.get(i + 1).map_or(1e9, |x| x.0));
            if v.reversed { ((len - b).max(0.0), len - a, c[i].1.clone()) } else { (a, b, c[i].1.clone()) }
        })
        .collect()
}

fn lum(c: [f32; 3]) -> f32 {
    let f = |v: f32| {
        let v = v / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

/// 그림의 색을 위에서 아래로 뽑아 그라디언트로. 글자가 놓이는 곳은 검은 글자가 읽히게 밝히고
/// (대비 6 이상), 맨 아래 지도는 그림이 어두우면 어둡게 둡니다
pub fn image_stops(i: &image::RgbImage) -> Vec<(f32, [u8; 3])> {
    let small = image::imageops::resize(i, 16, 60, image::imageops::FilterType::Triangle);
    let band = |a: u32, b: u32| -> [f32; 3] {
        let mut s = [0.0f32; 3];
        for y in a..b {
            for x in 0..16 {
                let p = small.get_pixel(x, y);
                for k in 0..3 {
                    s[k] += p[k] as f32;
                }
            }
        }
        s.map(|v| v / ((b - a) * 16) as f32)
    };
    let toward = |c: [f32; 3], goal: f32, ok: &dyn Fn(f32) -> bool| {
        let mut c = c;
        for _ in 0..64 {
            if ok(lum(c)) {
                break;
            }
            c = c.map(|v| v + (goal - v) * 0.06);
        }
        c.map(|v| v.round() as u8)
    };
    // 글자색 #15181E 의 밝기는 0.0093 → 대비 6 이면 바탕은 0.306 이상
    let bright = |c| toward(c, 255.0, &|l| l >= 0.306);
    let mut out: Vec<(f32, [u8; 3])> =
        [(0.0, 0, 12), (330.0, 12, 24), (760.0, 24, 36), (1072.0, 36, 48)].map(|(y, a, b)| (y, bright(band(a, b)))).to_vec();
    let low = band(48, 60);
    let low = if lum(low) < 0.18 { toward(low, 0.0, &|l| l <= 0.075) } else { bright(low) };
    out.push((1112.0, low));
    out.push((1350.0, low.map(|v| (v as f32 * 0.78) as u8)));
    if lum(low.map(|v| v as f32)) >= 0.18 {
        out.last_mut().unwrap().1 = low;
    }
    out
}

/// 분석과 그리기에 쓰는 소리 파형을 만듭니다: 스템은 더한 소리로
pub fn mix_peaks(parts: &[Vec<f32>], reversed: bool) -> Peaks {
    let p = match parts {
        [one] => Peaks::from_mono(one),
        _ => {
            let mut y = vec![0.0f32; parts.iter().map(Vec::len).max().unwrap_or(0)];
            parts.iter().for_each(|p| y.iter_mut().zip(p).for_each(|(a, b)| *a += b));
            Peaks::from_mono(&y)
        }
    };
    if reversed { p.reversed() } else { p }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    fn open(lengths: &[f64]) -> Analysis {
        let mut b = FlpBuilder::new("26.2.3.1", 60.0);
        let files = ["1_Night Boat - 320_(Vocals)", "other", "Night Boat - 320 - Part_1", "VOX001", "1_Night Boat - 320_(Instrumental)", "VOX002"];
        for (i, f) in files.iter().enumerate() {
            let c = Ch::new(i as u16, &format!("C:\\s\\{f}.wav"));
            b.channel(if i == 2 { c.reversed() } else { c });
        }
        let clip = |ch: u16, beat: u32, len: u32| It::clip(ch, 96 * beat, 96 * len, 1000.0, 1000.0 + len as f32 * 1000.0);
        // 많이 쓰인 순서가 파일 순서
        b.arrangement("", &[clip(0, 0, 30), clip(1, 30, 25), clip(2, 60, 20), clip(3, 80, 18), clip(4, 100, 15), clip(5, 80, 10)]);
        let f = crate::flp::parse(&b.build()).unwrap();
        let len = files.iter().zip(lengths).map(|(f, l)| (format!("C:\\s\\{f}.wav"), *l)).collect();
        crate::analyze::analyze(&f, &len)
    }
    fn titles(t: &[RowView]) -> Vec<&str> {
        t.iter().map(|v| v.title.as_str()).collect()
    }

    #[test]
    fn odd_values_do_not_stop_it() {
        let dir = tempfile_dir();
        let f = dir.join("odd.json");
        let put = |s: &str| std::fs::write(&f, s).unwrap();
        put(r#"{"name": "다른 프로그램", "version": 3}"#);
        assert_eq!(Project::load(&f).unwrap_err().code, "project_not_ours");
        put(r#"{"wav": "a", "package": "b", "pages": [-1e300, 32, 1e300, 0], "cuts": [-5, 8], "range": [90, 10], "start": 1e300,
            "samples": {"x": {"bpm": 0, "label_cuts": [[9, "b"], [-1, "c"], [2, "a"]]}}}"#);
        let p = Project::load(&f).unwrap();
        assert_eq!((&p.pages[..], &p.cuts[..], p.range, p.start), (&[0.0, 32.0][..], &[8.0][..], None, None));
        assert_eq!((p.samples["x"].bpm, p.samples["x"].label_cuts.clone().unwrap()), (None, vec![(2.0, "a".into()), (9.0, "b".into())]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_lost_picture_is_left_out() {
        let p = Project { cover: Some("/없음/커버.png".into()), background: BackChoice::Image("/없음/배경.png".into()), ..Default::default() };
        let l = p.look(vec![], 120.0, &|_| None);
        assert!(l.cover.is_none() && l.background == Background::Plain);
        assert_eq!(p.lost(&[], &|_| None), [PathBuf::from("/없음/커버.png"), PathBuf::from("/없음/배경.png")]);
    }

    #[test]
    fn parts_are_in_order_and_start_at_zero() {
        let part = |at: f64, artist: &str| Part { at, artist: artist.into(), photo: None };
        let mut p = Project { wav: "a.wav".into(), package: "a.zip".into(), ..Default::default() };
        p.set_parts(vec![part(64.0, "b"), part(8.0, "a"), part(64.0, "c"), part(f64::NAN, "d")]);
        assert_eq!(p.parts, [part(0.0, "a"), part(64.0, "b")]);

        let dir = tempfile_dir();
        let f = dir.join("x.json");
        p.save(&f).unwrap();
        assert_eq!(Project::load(&f).unwrap().parts, p.parts);
        assert!(std::fs::read_to_string(&f).unwrap().contains("\"format\": 3"));
        // 파트가 없으면 앞 판에서도 열리는 형식 그대로
        p.set_parts(vec![]);
        p.save(&f).unwrap();
        let s = std::fs::read_to_string(&f).unwrap();
        assert!(s.contains("\"format\": 2") && !s.contains("parts"));
        let _ = std::fs::remove_dir_all(dir);

        p.artist = "all".into();
        p.set_parts(vec![part(0.0, ""), part(60.0, "b")]);
        let l = p.look(vec![], 120.0, &|_| None);
        assert_eq!(l.parts.iter().map(|x| (x.t, x.artist.as_str())).collect::<Vec<_>>(), [(0.0, "all"), (30.0, "b")]);
    }
    fn tempfile_dir() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("sampletrace-project-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn same_songs_sit_together_and_are_offered() {
        let a = open(&[200.0, 90.0, 60.0, 80.0, 200.2, 80.0]);
        let mut p = Project::default();
        let t = p.table(&a, &HashMap::new());
        assert_eq!(titles(&t), ["Night Boat", "Night Boat", "Night Boat", "other", "VOX001", "VOX002"]);
        assert_eq!(t.iter().map(|v| v.label.as_str()).collect::<Vec<_>>()[..3], ["VOCALS", "FULL MIX", "INST."]);
        // 역재생은 나란히만 두고, 길이가 같은 둘과 나눈 파일 둘은 물어봄
        let k = |f: &str| format!("C:\\s\\{f}.wav");
        let want = [
            vec![k("1_Night Boat - 320_(Vocals)"), k("1_Night Boat - 320_(Instrumental)")],
            vec![k("VOX001"), k("VOX002")],
        ];
        assert_eq!(p.offers(&a, &t), want);
        // 따로 두기로 한 것과 이미 합친 것은 묻지 않음
        p.apart.push(want[0].clone());
        for x in &want[1] {
            p.samples.insert(x.clone(), Edit { group: Some(1), ..Default::default() });
        }
        let t = p.table(&a, &HashMap::new());
        assert!(p.offers(&a, &t).is_empty());
        // 직접 고친 제목은 그대로이고, 순서를 고쳤으면 옮기지 않음
        p.samples.insert(k("other"), Edit { title: Some("1_내 제목 - 320".into()), ..Default::default() });
        p.order = vec![k("VOX002"), k("other")];
        assert_eq!(titles(&p.table(&a, &HashMap::new()))[..2], ["VOX002", "1_내 제목 - 320"]);
        // 길이가 다르면 파형을 더할 수 없어 묻지 않음
        let a = open(&[200.0, 90.0, 60.0, 80.0, 120.0, 80.0]);
        let p = Project::default();
        assert_eq!(p.offers(&a, &p.table(&a, &HashMap::new())).len(), 1);
        // 아티스트가 다르면 제목이 같아도 다른 곡
        let mut p = Project::default();
        for (f, who) in [("1_Night Boat - 320_(Vocals)", "a"), ("1_Night Boat - 320_(Instrumental)", "b")] {
            p.samples.insert(k(f), Edit { artist: Some(who.into()), ..Default::default() });
        }
        let a = open(&[200.0, 90.0, 60.0, 80.0, 200.0, 80.0]);
        assert_eq!(p.offers(&a, &p.table(&a, &HashMap::new())).len(), 1);
    }
}

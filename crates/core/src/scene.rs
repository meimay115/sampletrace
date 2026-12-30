//! 언제 어떤 줄을 어디에 어떤 창으로 보일지 정합니다. 규칙은 참고 코드 song4/v6.py 를 따릅니다.
//! 시간은 모두 초, 원본 위치(a, e)는 재생되는 소리 기준(역재생이면 뒤집힌 소리)입니다.

use crate::analyze::NoteBar;
use crate::flp::Flp;
use crate::paint::Canvas;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub const FPS: f64 = 30.0;
/// 파형을 재는 소리의 샘플레이트와 한 칸의 샘플 수
pub const PEAK_RATE: u32 = 44100;
pub const PEAK_BLOCK: usize = 16;
const PPS: f64 = PEAK_RATE as f64 / PEAK_BLOCK as f64;

/// 줄 높이, 띠가 붙은 줄 높이, 맨 아래 음성 줄 높이
pub const ROW_H: i32 = 120;
pub const CHOP_H: i32 = 154;
pub const VOICE_H: i32 = 80;
/// 피아노롤 줄 높이
pub const MIDI_H: i32 = 154;
/// 줄이 놓이는 곳의 위 끝. 높이는 `Frame::area`
pub const AREA_Y: i32 = 146;
const MAX_ROWS: usize = 9;

/// 영상 크기와 그에 따른 자리. 처음 모양은 1080×1350 이고, 크기가 달라지면 줄이 놓이는 곳만 늘거나 줆
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
}
impl Default for Frame {
    fn default() -> Self {
        Frame { w: 1080, h: 1350 }
    }
}
impl Frame {
    pub fn area(&self) -> i32 {
        self.h as i32 - 508
    }
    /// 맨 아래 작은 줄의 자리
    pub fn bottom_y(&self) -> i32 {
        AREA_Y + self.area() + 8
    }
}

/// 한 파일의 파형. 0~1, 99.9% 지점이 1
#[derive(Clone, Debug, Default)]
pub struct Peaks(pub Vec<f32>);

impl Peaks {
    pub fn from_mono(mono: &[f32]) -> Peaks {
        let mut v: Vec<f32> =
            mono.chunks_exact(PEAK_BLOCK).map(|c| c.iter().fold(0.0f32, |m, x| m.max(x.abs()))).collect();
        let top = percentile(&v, 99.9).max(1e-6);
        v.iter_mut().for_each(|x| *x /= top);
        Peaks(v)
    }
    pub fn secs(&self) -> f64 {
        self.0.len() as f64 / PPS
    }
    pub fn reversed(mut self) -> Peaks {
        self.0.reverse();
        self
    }
    /// 가로 n 칸의 높이. s 부터 w 초
    pub fn cols(&self, s: f64, w: f64, n: usize) -> Vec<f32> {
        let at = |i: usize| ((s + i as f64 * w / n as f64) * PPS).floor() as i64;
        let len = self.0.len() as i64;
        (0..n)
            .map(|i| {
                let (a, b) = (at(i), at(i + 1));
                if a < 0 || b >= len - 1 {
                    return 0.0;
                }
                let (a, b) = (a as usize, (b as usize).max(a as usize + 1));
                self.0[a..b].iter().cloned().fold(0.0, f32::max).min(1.0)
            })
            .collect()
    }
    /// [a, e] 초 사이에서 가장 큰 값
    fn max_in(&self, a: f64, e: f64) -> f32 {
        let i = ((a * PPS).max(0.0) as usize).min(self.0.len());
        let j = ((e * PPS).max(0.0) as usize + 1).clamp(i, self.0.len());
        self.0[i..j].iter().cloned().fold(0.0, f32::max)
    }
}

/// numpy 의 percentile (사이는 곧게 이음)
pub fn percentile(v: &[f32], q: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    let x = (s.len() - 1) as f64 * q / 100.0;
    let i = x as usize;
    let (_, lo, rest) = s.select_nth_unstable_by(i, f32::total_cmp);
    let hi = rest.iter().cloned().fold(f32::INFINITY, f32::min);
    let lo = *lo;
    if hi.is_finite() { lo + (hi - lo) * (x - i as f64) as f32 } else { lo }
}

/// 줄 하나를 만드는 재료
#[derive(Clone, Debug)]
pub struct RowSpec {
    pub reversed: bool,
    pub place: Place,
    /// 피치와 BPM 을 적을지
    pub meta: bool,
    pub pitch: Option<i32>,
    pub orig_bpm: Option<f64>,
    pub files: Vec<FileSpec>,
    /// 여러 파일이 한 곡의 스템이라 시간축을 함께 쓸 때, 모두 더한 소리의 파형
    pub stems: Option<Arc<Peaks>>,
    /// 피아노롤 줄의 음: (음, 파일 번호). 시작하는 순서
    pub notes: Vec<(NoteBar, usize)>,
    /// 피아노롤 줄에서 음이 이어지는 구간: (부터, 까지, 파일 번호)
    pub spans: Vec<(f64, f64, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Center,
    /// 피아노롤: 아래쪽에 음을 그림. 맨 아래 작은 줄이 함께 나오면 그 밑에
    Midi,
    /// 맨 아래 작은 줄. 이런 것은 모두 한 줄에 모임
    Bottom,
    /// 대사 묶음의 재료. 모두 모아서 아래 둘로 나눔
    Voices,
    /// 가끔 나오는 대사: 그때만 크게 한 줄
    Speech,
    /// 자주 쓰는 대사: 그 8마디에 쓰이는 것만 한 줄에 나란히
    Group,
}

#[derive(Clone, Debug)]
pub struct FileSpec {
    pub face: Face,
    pub pieces: Vec<Piece>,
    pub peaks: Arc<Peaks>,
}

/// 줄에 적히는 것
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub title: String,
    pub artist: String,
    pub label: String,
    /// 원본 시간 구간별 라벨 (없는 곳은 label). 재생되는 소리 기준
    pub label_ranges: Vec<(f64, f64, String)>,
    pub color: [u8; 3],
    /// 정사각형 그림
    pub cover: Option<Arc<Canvas>>,
}
impl Face {
    /// 이 클립에 적을 라벨: 가장 길게 걸친 구간의 것
    pub fn label(&self, c: &Clip) -> &str {
        let over = |a: f64, b: f64| (c.e.min(b) - c.a.max(a)).max(0.0);
        let mut best = (&self.label, (c.e - c.a) - self.label_ranges.iter().map(|x| over(x.0, x.1)).sum::<f64>());
        for x in &self.label_ranges {
            if over(x.0, x.1) > best.1 + 1e-6 {
                best = (&x.2, over(x.0, x.1));
            }
        }
        best.0
    }
}

type Src = (Face, Arc<Peaks>);

/// 플레이리스트 클립 하나
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub t0: f64,
    pub t1: f64,
    pub a: f64,
    pub e: f64,
    /// 센트
    pub pitch: i32,
    pub oneshot: bool,
}

/// flp 에서 이 샘플을 쓰는 클립들. 음소거와 꺼진 채널은 뺌
pub fn pieces(flp: &Flp, path: &str, pitch: Option<i32>, reversed: bool) -> Vec<Piece> {
    let tick = flp.secs(1.0);
    let mut o = vec![];
    for c in flp.channels.iter().filter(|c| c.enabled && c.path.as_deref() == Some(path) && c.reversed == reversed) {
        if pitch.is_some_and(|p| p != c.pitch) {
            continue;
        }
        for it in flp.playlist().items.iter().filter(|i| i.is_channel() && i.index == c.id && !i.muted()) {
            let (t0, t1) = (it.pos as f64 * tick, (it.pos as f64 + it.len as f64) * tick);
            let p = Piece {
                t0,
                t1,
                a: it.start_ms as f64 / 1000.0,
                e: it.end_ms as f64 / 1000.0,
                pitch: c.pitch,
                oneshot: it.is_oneshot(),
            };
            if t1 > t0 && (p.oneshot || (p.e > p.a && p.a > -0.001)) {
                o.push(p);
            }
        }
    }
    o.sort_by(|x, y| x.t0.total_cmp(&y.t0));
    o
}

#[derive(Clone, Debug)]
pub struct SceneSpec {
    pub bpm: f64,
    pub secs: f64,
    /// 화면을 넘기는 곳 (초). 첫 값은 0
    pub pages: Vec<f64>,
    pub rows: Vec<RowSpec>,
    /// 한 화면의 마디 수
    pub bars: usize,
    /// 소리가 끝난 뒤에도 줄을 남겨 둘 박
    pub stay: f64,
    pub frame: Frame,
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub t0: f64,
    pub t1: f64,
    pub a: f64,
    pub e: f64,
    /// 줄 안의 파형 번호
    pub src: usize,
    /// (이때부터, 센트)
    pub pitches: Vec<(f64, i32)>,
}
impl Clip {
    pub fn ratio(&self) -> f64 {
        (self.e - self.a) / (self.t1 - self.t0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    /// 같은 곳 반복: 가운데
    Pin,
    /// 여러 곳을 끊어 씀: 아래에 조각 띠
    Chop,
}

#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub start: f64,
    pub width: f64,
    pub kind: Kind,
}

pub struct Row {
    pub spec: RowSpec,
    /// 적을 것과 파형. 스템을 묶은 줄은 하나
    pub src: Vec<Src>,
    pub clips: Vec<Clip>,
    pub windows: HashMap<(usize, usize), Window>,
    /// 조각 띠가 붙는 화면 → 조각들의 원본 위치
    pub chops: BTreeMap<usize, Vec<(f64, f64)>>,
    /// 소리가 이어지는 구간
    pub on: Vec<(f64, f64)>,
    /// 줄이 떠 있는 구간
    pub shown: Vec<(f64, f64)>,
    /// 대사 묶음: 화면마다 나란히 놓을 것
    pub cards: HashMap<usize, Cards>,
}

/// 한 화면(8마디)의 대사 묶음
#[derive(Clone, Debug, Default)]
pub struct Cards {
    /// 나란히 놓을 대사(파형 번호), 처음 나온 순서
    pub who: Vec<usize>,
    /// 이 화면에서 쓰인 클립
    pub used: Vec<usize>,
    /// 아래 띠들. 가장 자주 쓰는 대사는 따로 한 띠
    pub lanes: Vec<Vec<usize>>,
}

/// 가끔 나오는 대사 줄의 높이, 대사 칸의 파형 높이, 띠 높이와 사이
pub const SPEECH_H: i32 = 158;
pub const CARD_H: i32 = 86;
pub const LANE_H: i32 = 32;
pub const LANE_GAP: i32 = 6;
/// 대사 줄은 앞뒤로 조금 띄움
const VOICE_GAP: i32 = 16;
/// 이만큼 쓰이면 자주 쓰는 대사
const OFTEN: usize = 4;

impl Cards {
    pub fn height(&self) -> i32 {
        if self.who.is_empty() { 0 } else { 38 + 22 + CARD_H + 2 + 22 + self.lanes.len() as i32 * (LANE_H + LANE_GAP) + 10 }
    }
}

/// 한 프레임에서 한 줄의 자리
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slot {
    pub y: f32,
    pub alpha: f32,
    pub h: i32,
    /// 대사 묶음과 피아노롤이 보여 줄 화면 (사라지는 동안에도 그대로)
    pub page: usize,
}

pub struct Scene {
    pub bpm: f64,
    pub secs: f64,
    pub frames: usize,
    pub pages: Vec<f64>,
    pub bars: usize,
    pub frame: Frame,
    pub rows: Vec<Row>,
    /// frames × rows
    pub slots: Vec<Slot>,
    /// 줄이 너무 많아 몇 줄이 빠지는 구간 (초)
    pub crowded: Vec<(f64, f64)>,
}

impl Scene {
    pub fn beat(&self) -> f64 {
        60.0 / self.bpm
    }
    pub fn page_secs(&self) -> f64 {
        self.bars as f64 * 4.0 * self.beat()
    }

    pub fn build(spec: &SceneSpec) -> Scene {
        let g = Grid { beat: 60.0 / spec.bpm, pages: &spec.pages, bars: spec.bars, stay: spec.stay };
        let mut rows = vec![];
        let bottom: Vec<&RowSpec> = spec.rows.iter().filter(|r| r.place == Place::Bottom).collect();
        for r in spec.rows.iter().filter(|r| r.place == Place::Center) {
            let (src, clips) = g.pick(r);
            for (i, clips) in g.split(clips, r.stems.is_some()).into_iter().enumerate() {
                if clips.is_empty() {
                    continue;
                }
                let (windows, chops) = g.windows(&clips);
                // 스템 위에서 따로 뺀 조각 줄은 조각 사이가 길어도 깜빡이지 않게 더 기다림
                let hold = if r.stems.is_some() && i == 1 { 4.0 } else { g.hold() };
                let on = g.intervals(&clips, hold);
                rows.push(Row { spec: r.clone(), src: src.clone(), clips, windows, chops, on, shown: vec![], cards: HashMap::new() });
            }
        }
        for r in spec.rows.iter().filter(|r| r.place == Place::Midi) {
            let src: Vec<Src> = r.files.iter().map(|f| (f.face.clone(), f.peaks.clone())).collect();
            let clip = |&(t0, t1, src): &(f64, f64, usize)| Clip { t0, t1, a: t0, e: t1, src, pitches: vec![(t0, 0)] };
            let mut clips: Vec<Clip> = r.spans.iter().map(clip).collect();
            clips.sort_by(|x, y| x.t0.total_cmp(&y.t0));
            if !clips.is_empty() {
                let on = g.intervals(&clips, g.hold());
                rows.push(Row { spec: r.clone(), src, clips, windows: HashMap::new(), chops: BTreeMap::new(), on, shown: vec![], cards: HashMap::new() });
            }
        }
        // 한 화면보다 긴 샘플은 저마다 한 줄에서 쓰는 구간만, 짧은 음성은 모두 한 줄에서 통째로
        let (long, short): (Vec<&RowSpec>, Vec<&RowSpec>) = bottom.into_iter().partition(|r| g.long(r));
        for r in long {
            let (src, clips) = g.pick(r);
            for clips in g.split(clips, false).into_iter().filter(|c| !c.is_empty()) {
                let (windows, chops) = g.windows(&clips);
                let on = g.intervals(&clips, g.hold());
                rows.push(Row { spec: r.clone(), src: src.clone(), clips, windows, chops, on, shown: vec![], cards: HashMap::new() });
            }
        }
        if !short.is_empty() {
            let mut all = RowSpec { files: vec![], stems: None, ..short[0].clone() };
            all.files = short.iter().flat_map(|r| r.files.iter().cloned()).collect();
            let (src, clips) = g.pick(&all);
            if !clips.is_empty() {
                let clips = join(clips);
                let mut windows = HashMap::new();
                for (i, c) in clips.iter().enumerate() {
                    let d = src[c.src].1.secs();
                    for p in 0..spec.pages.len() {
                        windows.insert((p, i), Window { start: -0.03 * d, width: 1.06 * d, kind: Kind::Plain });
                    }
                }
                let on = g.intervals(&clips, g.hold());
                rows.push(Row { spec: all, src, clips, windows, chops: BTreeMap::new(), on, shown: vec![], cards: HashMap::new() });
            }
        }
        // 대사 줄은 곡들보다 위에
        let voices: Vec<&RowSpec> = spec.rows.iter().filter(|r| r.place == Place::Voices).collect();
        if !voices.is_empty() {
            let mut all = RowSpec { files: vec![], stems: None, meta: false, ..voices[0].clone() };
            all.files = voices.iter().flat_map(|r| r.files.iter().cloned()).collect();
            let mut v = g.voices(&all);
            v.append(&mut rows);
            rows = v;
        }
        let mut s = Scene {
            bpm: spec.bpm,
            secs: spec.secs,
            frames: (spec.secs * FPS).ceil().max(1.0) as usize,
            pages: spec.pages.clone(),
            bars: spec.bars,
            frame: spec.frame,
            rows,
            slots: vec![],
            crowded: vec![],
        };
        s.layout(g.hold());
        s
    }

    fn grid(&self) -> Grid<'_> {
        Grid { beat: self.beat(), pages: &self.pages, bars: self.bars, stay: 0.0 }
    }
    pub fn page(&self, t: f64) -> usize {
        self.grid().page(t)
    }
    pub fn page_of(&self, c: &Clip, t: f64) -> usize {
        self.grid().page_of(c, t)
    }

    /// 이 순간 조각 띠가 붙는지
    pub fn chopped(&self, r: &Row, t: f64) -> bool {
        r.last(t).is_some_and(|i| {
            let c = &r.clips[i];
            r.chops.contains_key(&self.page_of(c, t.max(c.t0).min(c.t1 - 1e-3)))
        })
    }

    pub fn slot(&self, frame: usize, row: usize) -> Slot {
        self.slots[frame * self.rows.len() + row]
    }

    /// 줄의 위치를 모든 프레임에서 미리 계산합니다
    fn layout(&mut self, hold: f64) {
        let place = |r: &Row| r.spec.place;
        let low_down = |r: &Row| matches!(r.spec.place, Place::Bottom | Place::Midi);
        let mut starts: Vec<f64> =
            self.rows.iter().filter(|r| !low_down(r)).flat_map(|r| r.on.iter().map(|x| x.0)).collect();
        if self.rows.iter().any(|r| place(r) == Place::Group) {
            starts.extend(&self.pages);
        }
        starts.sort_by(f64::total_cmp);
        for r in &mut self.rows {
            // 끝난 줄은 2박까지 기다렸다가 다음 줄이 나올 때 함께 자리를 옮김
            r.shown = r
                .on
                .iter()
                .map(|&(a, b)| {
                    let next = starts.iter().find(|q| **q > b && **q <= b + hold);
                    (a, if low_down(r) { b } else { *next.unwrap_or(&b) })
                })
                .collect();
        }
        let n = self.rows.len();
        let area = self.frame.area();
        let mut cur = vec![Slot { h: ROW_H, ..Default::default() }; n];
        let mut slots = Vec::with_capacity(self.frames * n);
        let mut want_low = vec![(0, VOICE_H); n];
        let hit = |v: &[(f64, f64)], t: f64| v.iter().find(|(a, b)| *a <= t && t < *b).map(|x| x.1);
        for f in 0..self.frames {
            let t = f as f64 / FPS + 1e-3;
            let page = self.page(t);
            let shown = |i: usize| hit(&self.rows[i].shown, t).is_some();
            // 세로로 긴 영상에서는 줄도 키움
            let grow = |area: i32| (area as f64 / 842.0).clamp(1.0, 1.4);
            // 아래쪽 줄이 여럿이면 위로 쌓고, 가운데는 그만큼 좁힘. 피아노롤이 가장 밑이라 짧은 음성이 오가도 흔들리지 않음
            let rolls = (0..n).filter(|&i| place(&self.rows[i]) == Place::Midi && shown(i)).count() as i32;
            let roll_h = ((MIDI_H as f64 * grow(area)) as i32).min((area + 88) * 2 / 5 / rolls.max(1)).max(60);
            let mut low = 0;
            for p in [Place::Midi, Place::Bottom] {
                for i in (0..n).rev().filter(|&i| place(&self.rows[i]) == p && shown(i)) {
                    want_low[i] = (low, if p == Place::Midi { roll_h } else { VOICE_H });
                    low += want_low[i].1;
                }
            }
            let area = area - (low - VOICE_H).max(0);
            // 대사 줄: (줄, 높이)
            let talk: Vec<(usize, i32)> = (0..n)
                .filter(|&i| shown(i))
                .filter_map(|i| match place(&self.rows[i]) {
                    Place::Speech => Some((i, SPEECH_H)),
                    Place::Group => self.rows[i].cards.get(&page).map(|c| (i, c.height())).filter(|x| x.1 > 0),
                    _ => None,
                })
                .collect();
            let mut on: Vec<usize> = (0..n).filter(|&i| place(&self.rows[i]) == Place::Center && shown(i)).collect();
            let used: i32 = talk.iter().map(|x| x.1 + VOICE_GAP).sum();
            // 가장 작게 줄여도 들어가지 않는 줄은 뺌
            let most = MAX_ROWS.min(((area - used) / (ROW_H * 2 / 5)).max(1) as usize);
            if on.len() > most {
                on.retain(|&i| hit(&self.rows[i].on, t).is_some());
            }
            if on.len() > most {
                match self.crowded.last_mut() {
                    Some(l) if t - l.1 < 1.0 => l.1 = t,
                    _ => self.crowded.push((t, t)),
                }
            }
            while on.len() > most {
                let k = (0..on.len())
                    .min_by(|&x, &y| hit(&self.rows[on[x]].on, t).unwrap().total_cmp(&hit(&self.rows[on[y]].on, t).unwrap()))
                    .unwrap();
                on.remove(k);
            }
            let hs: Vec<i32> = on.iter().map(|&i| if self.chopped(&self.rows[i], t) { CHOP_H } else { ROW_H }).collect();
            let sc = ((area - used) as f64 / hs.iter().sum::<i32>().max(1) as f64).clamp(0.4, grow(area));
            let hs: Vec<i32> = hs.iter().map(|h| (*h as f64 * sc) as i32).collect();
            let mut top = AREA_Y as f64 + (area - used - hs.iter().sum::<i32>()) as f64 / 2.0;
            let mut want = vec![None; n];
            for &(i, h) in &talk {
                want[i] = Some((top as f32, h));
                top += (h + VOICE_GAP) as f64;
            }
            for (&i, &h) in on.iter().zip(&hs) {
                want[i] = Some((top as f32, h));
                top += h as f64;
            }
            for i in 0..n {
                let s = &mut cur[i];
                if low_down(&self.rows[i]) {
                    let (under, h) = want_low[i];
                    let y = (self.frame.bottom_y() + VOICE_H - under - h) as f32;
                    s.y = if s.alpha < 0.02 { y } else { s.y + (y - s.y) * 0.27 };
                    s.h = h;
                    if shown(i) {
                        s.page = page;
                    }
                    s.alpha = if shown(i) {
                        s.alpha + (1.0 - s.alpha) * 0.5
                    } else if s.alpha > 0.03 {
                        s.alpha * 0.6
                    } else {
                        0.0
                    };
                } else if let Some((y, h)) = want[i] {
                    if s.alpha < 0.02 {
                        s.y = y;
                    }
                    (s.h, s.page) = (h, page);
                    s.y += (y - s.y) * 0.27;
                    s.alpha += (1.0 - s.alpha) * 0.5;
                } else {
                    s.alpha = if s.alpha > 0.03 { s.alpha * 0.5 } else { 0.0 };
                }
                if s.alpha > 0.98 {
                    s.alpha = 1.0;
                }
            }
            slots.extend_from_slice(&cur);
        }
        self.slots = slots;
    }
}

impl Row {
    /// 지금 울리는 클립
    pub fn playing(&self, t: f64) -> Option<usize> {
        let k = self.clips.partition_point(|c| c.t0 <= t + 1e-4);
        (k.saturating_sub(40)..k).rev().find(|&i| self.clips[i].t1 > t)
    }
    /// 지금 울리거나 바로 앞에 울린 클립
    pub fn last(&self, t: f64) -> Option<usize> {
        self.playing(t).or_else(|| self.clips.iter().rposition(|c| c.t0 <= t + 1e-3))
    }
    /// 대사 하나의 지금: (클립, 원본 위치, 재생선 세기)
    pub fn voice_now(&self, src: Option<usize>, t: f64, beat: f64) -> Option<(usize, f64, f32)> {
        let mine = |c: &&Clip| src.is_none_or(|s| c.src == s);
        let i = self.clips.iter().rposition(|c| mine(&c) && c.t0 <= t + 1e-4)?;
        let c = &self.clips[i];
        if t < c.t1 {
            return Some((i, c.a + (t - c.t0) * c.ratio(), 1.0));
        }
        let next = self.clips[i + 1..].iter().find(mine);
        let k = if next.is_some_and(|n| n.t0 - c.t1 <= beat + 0.01) { 1.0 } else { (1.0 - (t - c.t1) / 0.15).max(0.0) };
        Some((i, c.e, k as f32))
    }
    /// 대사 파일에서 보여 줄 구간. 긴 녹음이면 쓰인 데만
    pub fn voice_window(&self, src: usize, margin: f64) -> (f64, f64) {
        let d = self.src[src].1.secs();
        let used = self.clips.iter().filter(|c| c.src == src);
        let (lo, hi) = if d <= 15.0 {
            (0.0, d)
        } else {
            used.fold((f64::INFINITY, 0.0f64), |x, c| (x.0.min(c.a), x.1.max(c.e)))
        };
        let w = (hi - lo).max(0.1);
        (lo - margin * w, w * (1.0 + 2.0 * margin))
    }
    pub fn next_start(&self, t: f64) -> Option<f64> {
        self.clips.get(self.clips.partition_point(|c| c.t0 <= t)).map(|c| c.t0)
    }
    /// 이 줄이 마지막으로 나타난 때
    pub fn entered(&self, t: f64) -> f64 {
        self.on.iter().rev().find(|x| x.0 <= t + 1e-3).map_or(-9.0, |x| x.0)
    }
    pub fn window(&self, page: usize, now: usize, clip: usize) -> Window {
        self.windows
            .get(&(page, clip))
            .or_else(|| self.windows.get(&(now, clip)))
            .copied()
            .or_else(|| self.windows.iter().filter(|(k, _)| k.1 == clip).min_by_key(|(k, _)| k.0).map(|x| *x.1))
            .unwrap_or(Window { start: self.clips[clip].a, width: 1.0, kind: Kind::Plain })
    }
}

struct Grid<'a> {
    beat: f64,
    pages: &'a [f64],
    bars: usize,
    stay: f64,
}

impl Grid<'_> {
    fn bar(&self) -> f64 {
        4.0 * self.beat
    }
    fn hold(&self) -> f64 {
        2.05 * self.beat
    }
    /// 줄이 떠 있을 구간. 사이가 hold 보다 짧으면 이어짐
    fn intervals(&self, cl: &[Clip], hold: f64) -> Vec<(f64, f64)> {
        let stay = self.stay * self.beat;
        let mut o = intervals(cl, hold.max(stay));
        o.iter_mut().for_each(|x| x.1 += stay);
        o
    }
    fn page(&self, t: f64) -> usize {
        self.pages.partition_point(|p| *p <= t + 1e-3).saturating_sub(1)
    }
    fn end(&self, p: usize) -> f64 {
        self.pages.get(p + 1).copied().unwrap_or(1e9)
    }
    /// 원본이 한 화면에 다 들어가지 않는지
    fn long(&self, r: &RowSpec) -> bool {
        let ratio = r.files.iter().flat_map(|f| &f.pieces).find(|p| p.t1 > p.t0 && !p.oneshot).map_or(1.0, |p| (p.e - p.a) / (p.t1 - p.t0));
        r.files.iter().any(|f| f.peaks.secs() > self.bars as f64 * self.bar() * ratio)
    }
    /// 다음 화면으로 이어지는 짧은 앞꾸밈은 다음 화면에 넣음
    fn page_of(&self, c: &Clip, t: f64) -> usize {
        let p = self.page(t);
        match self.pages.get(p + 1) {
            Some(&n) if n - c.t0 > 0.0 && n - c.t0 < 1.3 && c.t1 > n + 0.05 => p + 1,
            _ => p,
        }
    }

    /// 무음을 자르고 스템을 한 줄로 합친 클립들
    fn pick(&self, r: &RowSpec) -> (Vec<Src>, Vec<Clip>) {
        let mut all: Vec<Clip> = vec![];
        for (i, f) in r.files.iter().enumerate() {
            for p in &f.pieces {
                let mut c = Clip { t0: p.t0, t1: p.t1, a: p.a, e: p.e, src: i, pitches: vec![(p.t0, p.pitch)] };
                if p.oneshot {
                    c.a = 0.0;
                    c.e = (p.t1 - p.t0).min(f.peaks.secs());
                    c.t1 = c.t0 + c.e;
                    if c.e <= 0.0 {
                        continue;
                    }
                }
                all.push(c);
            }
        }
        let own: Vec<Src> = r.files.iter().map(|f| (f.face.clone(), f.peaks.clone())).collect();
        all.sort_by(|x, y| x.t0.total_cmp(&y.t0));
        let mut cl: Vec<Clip> = all.into_iter().flat_map(|c| trim(c, &own)).collect();
        cl.sort_by(|x, y| x.t0.total_cmp(&y.t0));
        let Some(mix) = &r.stems else { return (own, cl) };
        // 무음은 파일마다 따로 보고, 그림은 함께 울리는 소리로
        cl.iter_mut().for_each(|c| c.src = 0);
        (vec![(own[0].0.clone(), mix.clone())], merge_stems(cl))
    }

    /// 같은 곡의 다른 자리 둘이 함께 울리면 두 줄로 나눔
    fn split(&self, clips: Vec<Clip>, stems: bool) -> Vec<Vec<Clip>> {
        let clips = join(clips);
        let both = |x: &Clip, y: &Clip| x.t1.min(y.t1) - x.t0.max(y.t0);
        if stems {
            // 긴 구절 위에 겹치는 짧은 조각은 화면마다 따로 봄
            let long = |c: &Clip| c.t1 - c.t0 > LONG;
            let longs: Vec<&Clip> = clips.iter().filter(|c| long(c)).collect();
            let page = |c: &Clip| self.pages.partition_point(|p| *p < c.t0 + 0.3);
            let mut count: BTreeMap<usize, usize> = BTreeMap::new();
            for c in clips.iter().filter(|c| !long(c)) {
                if longs.iter().any(|y| both(c, y) > 0.05) {
                    *count.entry(page(c)).or_default() += 1;
                }
            }
            let hot: HashSet<usize> = count.into_iter().filter(|x| x.1 >= HOT).map(|x| x.0).collect();
            let (b, a): (Vec<Clip>, Vec<Clip>) = clips.iter().cloned().partition(|c| !long(c) && hot.contains(&page(c)));
            return if b.is_empty() { vec![clips] } else { vec![a, b] };
        }
        let (mut a, mut b): (Vec<Clip>, Vec<Clip>) = (vec![], vec![]);
        for c in clips {
            let ov = a.iter().rev().map(|y| both(&c, y)).fold(0.0, f64::max);
            if ov > 1.0 { b.push(c) } else { a.push(c) }
        }
        if b.is_empty() { vec![a] } else { vec![a, b] }
    }

    /// 대사들을 가끔 나오는 것과 자주 쓰는 것으로 나눔
    fn voices(&self, r: &RowSpec) -> Vec<Row> {
        let (mut src, clips) = self.pick(r);
        let clips = join(clips);
        let mut count = vec![0; src.len()];
        clips.iter().for_each(|c| count[c.src] += 1);
        // 많이 쓰인 순서
        let mut often: Vec<usize> = (0..src.len()).filter(|&i| count[i] >= OFTEN).collect();
        often.sort_by_key(|&i| std::cmp::Reverse(count[i]));
        let (many, few): (Vec<Clip>, Vec<Clip>) = clips.into_iter().partition(|c| often.contains(&c.src));
        let mut out = vec![];
        let mut add = |place, clips: Vec<Clip>, src: Vec<Src>, hold: f64, cards| {
            if !clips.is_empty() {
                let on = self.intervals(&clips, hold * self.beat);
                let spec = RowSpec { place, ..r.clone() };
                out.push(Row { spec, src, clips, windows: HashMap::new(), chops: BTreeMap::new(), on, shown: vec![], cards });
            }
        };
        add(Place::Speech, few, src.clone(), 2.5, HashMap::new());
        let mut cards = HashMap::new();
        for p in 0..self.pages.len() {
            let (a, b) = (self.pages[p], self.end(p));
            let used: Vec<usize> =
                (0..many.len()).filter(|&i| many[i].t0 < b - 0.02 && many[i].t1 > a + self.beat * 0.6).collect();
            let mut who: Vec<usize> = vec![];
            for &i in &used {
                if !who.contains(&many[i].src) {
                    who.push(many[i].src);
                }
            }
            let end = a + self.bars as f64 * self.bar();
            let (main, rest): (Vec<usize>, Vec<usize>) = (0..many.len())
                .filter(|&i| many[i].t1 > a && many[i].t0 < end && who.contains(&many[i].src))
                .partition(|&i| many[i].src == often[0]);
            let lanes = [rest, main].into_iter().filter(|l| !l.is_empty()).collect();
            cards.insert(p, Cards { who, used, lanes });
        }
        // 묶은 줄의 머리에는 대사 이름 대신 말한 사람을 적음
        if let Some(&i) = often.first() {
            let f = &src[i].0;
            let title = if f.artist.is_empty() { "VOICE".to_string() } else { f.artist.clone() };
            let label = if f.artist.is_empty() { String::new() } else { f.label.clone() };
            let head = Face { title, label, color: f.color, cover: f.cover.clone(), ..Default::default() };
            src.push((head, src[i].1.clone()));
        }
        add(Place::Group, many, src, 4.5, cards);
        out
    }

    #[allow(clippy::type_complexity)]
    fn windows(&self, clips: &[Clip]) -> (HashMap<(usize, usize), Window>, BTreeMap<usize, Vec<(f64, f64)>>) {
        struct Z {
            lo: f64,
            hi: f64,
            t: f64,
            r: f64,
            i: usize,
        }
        let mut win = HashMap::new();
        let mut chops = BTreeMap::new();
        for p in 0..self.pages.len() {
            let (a, b) = (self.pages[p], self.end(p));
            let mut z: Vec<Z> = vec![];
            for (i, c) in clips.iter().enumerate() {
                let (mut lo, hi) = (c.t0.max(a), c.t1.min(b));
                if hi - lo < 0.03 || self.page_of(c, lo) != p {
                    continue;
                }
                if c.t0 < a && self.page_of(c, c.t0) == p {
                    lo = c.t0;
                }
                let r = c.ratio();
                z.push(Z { lo: c.a + (lo - c.t0) * r, hi: c.a + (hi - c.t0) * r, t: lo, r, i });
            }
            if p > 0 {
                for (i, c) in clips.iter().enumerate() {
                    if c.t0 < a && c.t1 > a && self.page_of(c, c.t0) == p && !z.iter().any(|q| q.i == i) {
                        let r = c.ratio();
                        z.push(Z { lo: c.a, hi: c.a + (c.t1.min(b) - c.t0) * r, t: c.t0, r, i });
                    }
                }
            }
            if z.is_empty() {
                continue;
            }
            z.sort_by(|x, y| x.t.total_cmp(&y.t));
            let r0 = z[0].r;
            let mut w = self.bars as f64 * self.bar() * r0;
            let lo = z.iter().map(|q| q.lo).fold(f64::INFINITY, f64::min);
            let hi = z.iter().map(|q| q.hi).fold(f64::NEG_INFINITY, f64::max);
            let ext = hi - lo;
            let mut lens: Vec<f64> = z.iter().map(|q| q.hi - q.lo).collect();
            let played: f64 = lens.iter().sum();
            lens.sort_by(f64::total_cmp);
            let med = (lens[(lens.len() - 1) / 2] + lens[lens.len() / 2]) / 2.0;
            let spots: HashSet<i64> = z.iter().map(|q| (q.lo * 100.0).round() as i64).collect();
            let (start, kind);
            if z.len() > 6 && ext < 1.6 * med && spots.len() <= 2 {
                kind = Kind::Pin;
                w = (ext * 1.5).max(0.6);
                start = (lo + hi) / 2.0 - w / 2.0;
            } else if z.len() > 6 && spots.len() > 1 && med < self.bar() * 0.6 {
                kind = Kind::Chop;
                w = (ext * 1.12).max(2.0 * self.bar() * r0);
                start = (lo + hi) / 2.0 - w / 2.0;
            } else {
                kind = Kind::Plain;
                let first = z[0].lo - (z[0].t - a) * r0;
                if w < ext && ext < w * 1.16 {
                    w = ext;
                }
                if ext > w * 1.02 {
                    // 떨어진 여러 자리: 자리마다 창을 따로
                    let mut gs: Vec<(f64, f64, Vec<usize>)> = vec![];
                    for (k, q) in z.iter().enumerate() {
                        match gs.iter_mut().find(|g| q.hi.max(g.1) - q.lo.min(g.0) <= w * 1.02) {
                            Some(g) => {
                                g.0 = g.0.min(q.lo);
                                g.1 = g.1.max(q.hi);
                                g.2.push(k);
                            }
                            None => gs.push((q.lo, q.hi, vec![k])),
                        }
                    }
                    for (g0, g1, ks) in gs {
                        let q = &z[ks[0]];
                        // 앞꾸밈까지 넣어 8마디보다 조금 길어진 구절은 창도 그만큼 넓힘
                        let w = w.max(g1 - g0);
                        let s = if g1 - g0 < 0.55 * w {
                            (g0 + g1) / 2.0 - w / 2.0
                        } else {
                            (q.lo - (q.t - a) * q.r).max(g1 - w).min(g0)
                        };
                        for k in ks {
                            win.insert((p, z[k].i), Window { start: s, width: w, kind });
                        }
                    }
                    continue;
                }
                // 조금 긴 반복은 넓히지 않고 가운데
                start = if played > 1.3 * ext && ext < 0.55 * w {
                    (lo + hi) / 2.0 - w / 2.0
                } else {
                    first.max(hi - w).min(lo)
                };
            }
            for q in &z {
                win.insert((p, q.i), Window { start, width: w, kind });
            }
            if kind == Kind::Chop {
                let mut v: Vec<(f64, f64)> = z.iter().map(|q| (r3(q.lo), r3(q.hi))).collect();
                v.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
                v.dedup();
                chops.insert(p, v);
            }
        }
        (win, chops)
    }
}

/// 이보다 긴 클립은 구절, 짧으면 조각
const LONG: f64 = 1.2;
/// 한 화면에서 구절 위에 겹친 조각이 이만큼이면 줄을 따로 뺌
const HOT: usize = 3;
/// 이보다 작은 소리는 무음으로 봄 (파형 0~1 기준)
const QUIET: f32 = 0.03;

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// 앞뒤와 가운데의 긴 무음을 잘라 냄. 소리가 없는데 줄이 떠 있지 않게
fn trim(c: Clip, src: &[Src]) -> Vec<Clip> {
    let pk = &src[c.src].1;
    if c.t1 - c.t0 < LONG {
        return if pk.max_in(c.a, c.e) > QUIET { vec![c] } else { vec![] };
    }
    const ST: f64 = 0.05;
    let r = c.ratio();
    let n = (((c.e - c.a) / ST) as usize).max(1);
    let mut runs: Vec<(usize, usize)> = vec![];
    for k in 0..n {
        if pk.max_in(c.a + k as f64 * ST, c.a + (k + 1) as f64 * ST) > QUIET {
            match runs.last_mut() {
                Some(g) if (k - g.1) as f64 * ST < 1.6 * r => g.1 = k + 1,
                _ => runs.push((k, k + 1)),
            }
        }
    }
    runs.into_iter()
        .map(|(x, y)| {
            let mut o = c.clone();
            let (head, tail) = (x as f64 * ST, y as f64 * ST);
            if head > 0.4 {
                o.a = c.a + head;
                o.t0 = c.t0 + head / r;
                o.pitches[0].0 = o.t0;
            }
            if (n - y) as f64 * ST > 0.4 {
                o.e = c.a + tail;
                o.t1 = c.t0 + tail / r;
            }
            o
        })
        .collect()
}

/// 스템들이 같은 시각에 같은 자리를 부르면 하나로
fn merge_stems(cl: Vec<Clip>) -> Vec<Clip> {
    let (long, mut out): (Vec<Clip>, Vec<Clip>) = cl.into_iter().partition(|c| c.t1 - c.t0 > LONG);
    let mut m: Vec<(Clip, f64)> = vec![];
    for c in long {
        let off = c.a - c.t0 * c.ratio();
        match m.iter_mut().find(|(y, o)| (o - off).abs() < 0.06 && c.t0 <= y.t1 + 0.05) {
            Some((y, _)) => {
                if c.t1 > y.t1 {
                    (y.t1, y.e) = (c.t1, c.e);
                }
            }
            None => m.push((c, off)),
        }
    }
    let mut v: Vec<Clip> = m.into_iter().map(|x| x.0).collect();
    v.append(&mut out);
    v.sort_by(|x, y| x.t0.total_cmp(&y.t0));
    v
}

/// 원본에서도 곡에서도 바로 이어지는 것은 하나로
fn join(cl: Vec<Clip>) -> Vec<Clip> {
    let mut o: Vec<Clip> = vec![];
    for c in cl {
        let hit = o
            .iter_mut()
            .rev()
            .take(4)
            .find(|r| r.src == c.src && (r.t1 - c.t0).abs() < 0.004 && (r.e - c.a).abs() < 0.012 && r.a < c.a);
        match hit {
            Some(r) => {
                (r.t1, r.e) = (c.t1, c.e);
                r.pitches.extend(c.pitches);
            }
            None => o.push(c),
        }
    }
    o
}

fn intervals(cl: &[Clip], hold: f64) -> Vec<(f64, f64)> {
    let mut o: Vec<(f64, f64)> = vec![];
    for c in cl {
        match o.last_mut() {
            Some(l) if c.t0 - l.1 <= hold => l.1 = l.1.max(c.t1),
            _ => o.push((c.t0, c.t1)),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(name: &str, at: &[f64]) -> RowSpec {
        let pieces = at.iter().map(|&t| Piece { t0: t, t1: t + 1.0, a: 0.0, e: 1.0, pitch: 0, oneshot: true }).collect();
        let face = Face { title: name.into(), artist: "누군가".into(), label: "VOICE".into(), ..Default::default() };
        let peaks = Arc::new(Peaks::from_mono(&vec![0.5; PEAK_RATE as usize * 2]));
        let files = vec![FileSpec { face, pieces, peaks }];
        RowSpec { reversed: false, place: Place::Voices, meta: false, pitch: None, orig_bpm: None, files, stems: None, notes: vec![], spans: vec![] }
    }

    #[test]
    fn long_samples_at_the_bottom_turn_pages() {
        // 120 BPM: 한 화면은 16초. 60초짜리의 20~52초와 40~56초를 함께 쓰고, 짧은 음성이 겹침
        let long = |from: f64, t0: f64, t1: f64| {
            let mut r = voice("긴 것", &[]);
            r.place = Place::Bottom;
            r.files[0].peaks = Arc::new(Peaks::from_mono(&vec![0.5; PEAK_RATE as usize * 60]));
            r.files[0].pieces = vec![Piece { t0, t1, a: from, e: from + t1 - t0, pitch: 0, oneshot: false }];
            r
        };
        let mut short = voice("짧은 것", &[4.0, 20.0]);
        short.place = Place::Bottom;
        let rows = vec![short, long(20.0, 0.0, 32.0), long(40.0, 2.0, 18.0)];
        let mut spec = SceneSpec { bpm: 120.0, secs: 32.0, pages: vec![0.0, 16.0], rows, bars: 8, stay: 0.0, frame: Frame::default() };
        let s = Scene::build(&spec);
        assert_eq!(s.rows.len(), 3);
        for (p, start) in [(0, 20.0), (1, 36.0)] {
            let w = s.rows[0].window(p, p, 0);
            assert!((w.start - start).abs() < 0.01 && (w.width - 16.0).abs() < 0.01, "{w:?}");
        }
        // 셋이 함께 울릴 때 서로 겹치지 않음
        let mut y: Vec<i32> = (0..3).map(|i| s.slot(135, i)).inspect(|k| assert!(k.alpha > 0.9)).map(|k| k.y.round() as i32).collect();
        y.sort();
        assert!(y[1] - y[0] >= VOICE_H - 1 && y[2] - y[1] >= VOICE_H - 1 && y[2] == Frame::default().bottom_y(), "{y:?}");
        // 16마디 화면이면 30초까지는 한 번에 들어가지만 60초는 여전히 쓰는 데만
        (spec.bars, spec.pages) = (16, vec![0.0]);
        assert!((Scene::build(&spec).rows[0].window(0, 0, 0).width - 32.0).abs() < 0.01);
    }

    #[test]
    fn says_where_rows_are_left_out() {
        let song = |n: usize| {
            let row = |i: usize| {
                let mut r = voice("곡", &[]);
                r.place = Place::Center;
                let (t0, t1) = if i == 0 { (0.0, 30.0) } else { (10.0, 20.0) };
                r.files[0].pieces = vec![Piece { t0, t1, a: 0.0, e: 1.9, pitch: 0, oneshot: false }];
                r
            };
            Scene::build(&SceneSpec { bpm: 120.0, secs: 32.0, pages: vec![0.0, 16.0], rows: (0..n).map(row).collect(), bars: 8, stay: 0.0, frame: Frame::default() }).crowded
        };
        assert!(song(9).is_empty());
        let c = song(12);
        assert!(c.len() == 1 && (c[0].0 - 10.0).abs() < 0.1 && (c[0].1 - 20.0).abs() < 0.1, "{c:?}");
    }

    #[test]
    fn piano_roll_sits_under_the_bottom_row() {
        let roll = |t0: f64, t1: f64| {
            let mut r = voice("리드", &[]);
            (r.place, r.spans) = (Place::Midi, vec![(t0, t1, 0)]);
            r.notes = vec![(NoteBar { t0, t1, key: 60 }, 0)];
            r
        };
        let mut low = voice("음성", &[6.0, 7.0, 8.0]);
        low.place = Place::Bottom;
        for frame in [(1080, 1350), (1080, 1080), (1080, 1920), (1920, 1080)].map(|(w, h)| Frame { w, h }) {
            for rolls in 1..=3 {
                let mut rows = vec![low.clone()];
                rows.extend((0..rolls).map(|_| roll(0.0, 14.0)));
                for t in [8.0, 24.0] {
                    let mut mid = voice("곡", &[]);
                    mid.place = Place::Center;
                    mid.files[0].pieces = vec![Piece { t0: 0.0, t1: t, a: 0.0, e: 1.9, pitch: 0, oneshot: false }];
                    rows.push(mid);
                }
                let s = Scene::build(&SceneSpec { bpm: 120.0, secs: 32.0, pages: vec![0.0, 16.0], rows, bars: 8, stay: 0.0, frame });
                // 겹치지 않고, 가장 밑은 피아노롤
                let mut at: Vec<(i32, i32, Place)> = (0..s.rows.len()).map(|i| (s.slot(225, i), i)).filter(|k| k.0.alpha > 0.9).map(|(k, i)| (k.y.round() as i32, k.h, s.rows[i].spec.place)).collect();
                at.sort_by_key(|x| x.0);
                assert!(at.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0 + 1), "{frame:?} {at:?}");
                assert_eq!(at.last().map(|x| (x.0 + x.1, x.2)), Some((frame.bottom_y() + VOICE_H, Place::Midi)));
                assert_eq!(at.len(), rolls + 3);
                assert!(at[0].0 >= AREA_Y - 1, "{frame:?} {at:?}");
            }
        }
    }

    #[test]
    fn voices_split_by_how_often() {
        // 120 BPM: 한 화면은 16초
        let often = voice("자주", &[1.0, 3.0, 5.0, 7.0, 20.0]);
        let once = voice("한 번", &[10.0]);
        let s = Scene::build(&SceneSpec { bpm: 120.0, secs: 32.0, pages: vec![0.0, 16.0], rows: vec![often, once], bars: 8, stay: 0.0, frame: Frame::default() });
        let kinds: Vec<Place> = s.rows.iter().map(|r| r.spec.place).collect();
        assert_eq!(kinds, [Place::Speech, Place::Group]);
        let g = &s.rows[1];
        assert_eq!(g.src.last().unwrap().0.title, "누군가");
        assert_eq!(g.cards[&0].used.len(), 4);
        assert_eq!(g.cards[&1].used.len(), 1);
        assert_eq!(g.cards[&0].who, vec![0]);
    }
}

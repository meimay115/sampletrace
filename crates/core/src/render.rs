//! 한 순간의 화면 한 장. 미리 보기와 내보내기가 모두 이 함수를 부릅니다.
//! 모양은 참고 코드 song4/v6.py 와 같게 했습니다.

use crate::analyze::{mmss, NoteBar};
use crate::paint::{fit, hex, mix, width, Anchor, Canvas, Font, Rgb};
use crate::scene::*;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// 왼쪽 끝. 오른쪽도 이만큼 비움
const X0: i32 = 40;
const SONG_H: usize = 84;
/// 창 끝에서 이만큼 벗어난 재생선은 끝에 그림
const EDGE: f64 = 5e-4;
const MAP_H: i32 = 112;
/// 조각 띠
const STRIP_H: usize = 34;

#[derive(Clone, Debug, PartialEq)]
pub enum Background {
    Plain,
    /// (y, 색) 들을 이은 그라디언트
    Stops(Vec<(f32, [u8; 3])>),
}

/// 줄에 적을 것
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub pitch: bool,
    pub bpm: bool,
    pub label: bool,
    pub reverse: bool,
    pub cover: bool,
}
impl Default for Display {
    fn default() -> Self {
        Display { pitch: true, bpm: true, label: true, reverse: true, cover: true }
    }
}

pub struct Look {
    pub title: String,
    pub artist: String,
    /// 104×104 로 줄인 그림
    pub cover: Option<Canvas>,
    pub background: Background,
    /// 완성곡의 크기 (0~1). 칸 수는 `cells`
    pub song: Vec<f32>,
    pub display: Display,
    /// 합작 곡의 파트들. 첫 값은 0초부터. 비어 있으면 곡의 아티스트 하나
    pub parts: Vec<PartLook>,
    /// 프로필 사진을 제목 왼쪽에 크게. 아니면 이름 옆에 작게
    pub big_photo: bool,
}

/// 이때(초)부터 머리에 보일 아티스트
pub struct PartLook {
    pub t: f64,
    pub artist: String,
    /// `photo_size` 크기의 정사각형. 동그랗게 오려 보임
    pub photo: Option<Canvas>,
}
/// 프로필 사진의 크기: 제목 왼쪽(커버와 같음), 이름 옆
pub fn photo_size(big: bool) -> usize {
    if big { 104 } else { 40 }
}
/// 파트가 바뀔 때 이름과 사진이 겹쳐 바뀌는 시간 (초)
const PART_FADE: f64 = 0.25;

/// 맨 아래 곡 파형의 칸 수
pub fn cells(f: Frame) -> usize {
    f.w - 2 * X0 as usize
}
/// 자세한 파형을 칸 수에 맞게 줄임
pub fn squeeze(fine: &[f32], cells: usize) -> Vec<f32> {
    let n = fine.len();
    let mut v: Vec<f32> = (0..cells)
        .map(|i| {
            let s = &fine[i * n / cells..((i + 1) * n / cells).max(i * n / cells + 1).min(n)];
            s.iter().sum::<f32>() / s.len() as f32
        })
        .collect();
    let top = v.iter().cloned().fold(1e-9, f32::max);
    v.iter_mut().for_each(|x| *x /= top);
    v
}

/// 완성곡 파형: cells 칸으로 나눈 크기
pub fn song_shape(mono: &[f32], cells: usize) -> Vec<f32> {
    let n = mono.len();
    let mut v: Vec<f32> = (0..cells)
        .map(|i| {
            let (a, b) = (i * n / cells, ((i + 1) * n / cells).max(i * n / cells + 1).min(n));
            let s = &mono[a.min(b)..b];
            (s.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() as f32
        })
        .collect();
    let top = v.iter().cloned().fold(1e-9, f32::max);
    v.iter_mut().for_each(|x| *x = (*x / top).powf(1.3));
    v
}

type Head = Arc<(usize, Canvas, Vec<u8>)>;

pub struct Renderer {
    pub scene: Scene,
    show: Display,
    /// 크기에 맞춰 줄인 커버: (줄, 파형 번호, 크기)
    w: usize,
    h: usize,
    x1: i32,
    /// 파형이 놓이는 너비
    pw: usize,
    /// 맨 아래 곡 파형과 배치 지도의 자리
    song_y: i32,
    map_y: i32,
    /// 줄이 넘지 않는 아래 끝
    rows_end: usize,
    covers: RwLock<HashMap<(usize, usize, usize), Arc<Canvas>>>,
    ink: Rgb,
    ink2: Rgb,
    back: Canvas,
    /// 지나간 부분의 색 / 아직 안 온 부분의 색
    done: Canvas,
    todo: Canvas,
    mark: Rgb,
    strips: RwLock<HashMap<(usize, usize), Arc<(Canvas, Canvas)>>>,
    heads: RwLock<HashMap<HeadKey, Head>>,
    total: String,
    /// 파트마다의 머리 (이때부터, 그림)
    names: Vec<(f64, Canvas)>,
}

#[derive(PartialEq, Eq, Hash, Clone)]
struct HeadKey {
    row: usize,
    x0: i32,
    src: usize,
    label: String,
    small: bool,
    pitch: i32,
    bpm10: i64,
    flash: i32,
}

/// 그려 둔 것을 기억. 샘플이 아주 많은 곡에서 메모리가 끝없이 늘지 않게, 많아지면 비우고 다시 모음
fn keep<K: Eq + std::hash::Hash, V>(m: &RwLock<HashMap<K, V>>, k: K, v: V) {
    let mut g = m.write().unwrap();
    if g.len() >= 600 {
        g.clear();
    }
    g.insert(k, v);
}

/// 205, 102.5 처럼 필요할 때만 소수 한 자리
pub fn bpm_text(x: f64) -> String {
    let r = (x * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 0.05 { format!("{}", r.round()) } else { format!("{r:.1}") }
}
pub fn pitch_text(cents: i32) -> String {
    if cents == 0 {
        return "±0 st".into();
    }
    let sign = if cents > 0 { '+' } else { '−' };
    let a = cents.abs();
    if a % 100 == 0 { format!("{sign}{} st", a / 100) } else { format!("{sign}{:.2} st", a as f64 / 100.0) }
}

#[allow(non_snake_case)]
fn background(b: &Background, f: Frame) -> Canvas {
    let (W, H) = (f.w, f.h);
    let mut o = Canvas::new(W, H);
    let Background::Stops(ks) = b else {
        o.rect(0, 0, W as i32, H as i32, hex("E4E8EC"));
        return o;
    };
    // 색의 자리는 1350 높이 기준. 맨 아래 지도의 경계가 어긋나지 않게 그 위만 늘이거나 줄임
    let low = H as f32 - 278.0;
    let at = |y: f32| -> Rgb {
        let y = if H == 1350 { y } else if y <= low { y * 1072.0 / low } else { y - low + 1072.0 };
        let i = ks.partition_point(|k| k.0 <= y);
        let f = |k: &(f32, [u8; 3])| k.1.map(|v| v as f32);
        match (i.checked_sub(1).and_then(|i| ks.get(i)), ks.get(i)) {
            (Some(a), Some(b)) => mix(f(b), (y - a.0) / (b.0 - a.0), f(a)),
            (Some(a), None) | (None, Some(a)) => f(a),
            (None, None) => hex("E4E8EC"),
        }
    };
    // 이음매가 보이지 않게 조금 뭉개고, 띠가 지지 않게 잔 점을 섞음
    let lines: Vec<Rgb> = (0..H as i32 + 24).map(|y| at((y - 12).clamp(0, H as i32 - 1) as f32)).collect();
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    for y in 0..H {
        let c: Rgb = std::array::from_fn(|k| lines[y..y + 25].iter().map(|l| l[k]).sum::<f32>() / 25.0);
        for x in 0..W {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let n = (seed >> 40) as f32 / (1u64 << 24) as f32;
            let p = o.at(x, y);
            for k in 0..3 {
                p[k] = (c[k] + n).min(255.0) as u8;
            }
        }
    }
    o
}

/// 조각마다의 색: 앞은 진하고 뒤로 갈수록 옅게
fn shade(c: Rgb, j: usize, n: usize) -> Rgb {
    let u = j as f32 / (n.max(2) - 1) as f32;
    let k = 0.42 * (u * 2.0 - 1.0).max(0.0);
    c.map(|v| v * (0.62 + 0.38 * (u * 2.0).min(1.0)) + 255.0 * k - v * k)
}

fn color(r: &Row, src: usize) -> Rgb {
    r.src[src].0.color.map(|v| v as f32)
}

/// 거의 같은 곳에서 시작하는 조각은 하나로 봄
fn chop_spans(v: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut o: Vec<(f64, f64)> = vec![];
    for &(a, b) in v {
        match o.last_mut() {
            Some(l) if a - l.0 <= 0.03 => l.1 = l.1.max(b),
            _ => o.push((a, b)),
        }
    }
    o
}
fn nearest(ss: &[(f64, f64)], a: f64) -> usize {
    (0..ss.len()).min_by(|&i, &j| (ss[i].0 - a).abs().total_cmp(&(ss[j].0 - a).abs())).unwrap_or(0)
}

struct Now<'a> {
    t: f64,
    clip: &'a Clip,
    pos: f64,
}

impl Renderer {
    #[allow(non_snake_case)]
    pub fn new(scene: Scene, look: &Look) -> Renderer {
        let (W, H) = (scene.frame.w, scene.frame.h);
        let (X1, PW) = (W as i32 - X0, cells(scene.frame));
        let (SONG_Y, MAP_Y) = (H as i32 - 228, H as i32 - 130);
        let back = background(&look.background, scene.frame);
        let mean = |y0: usize, y1: usize| -> Rgb {
            let s = &back.px[y0 * W * 4..y1 * W * 4];
            std::array::from_fn(|k| s.iter().skip(k).step_by(4).map(|v| *v as f64).sum::<f64>() as f32 / ((y1 - y0) * W) as f32)
        };
        let light = |c: Rgb| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        let plain = look.background == Background::Plain;
        let ink = hex("15181E");
        let ink2 = if plain { hex("545C68") } else { hex("33383F") };
        let mut base = back.clone();

        // 머리: 커버, 제목, 아티스트, BPM
        // 사진을 넣은 파트가 하나라도 있으면 모든 파트에 자리를 둠. 바뀔 때 제목과 이름이 움직이지 않게
        let slot = look.parts.iter().any(|p| p.photo.is_some());
        let (mut tx, mut ty) = (X0 as f32, (86.0, 120.0));
        if let Some(c) = &look.cover {
            base.paste(c, X0 as usize, 20);
            (tx, ty) = (X0 as f32 + 122.0, (78.0, 117.0));
        }
        let size = photo_size(look.big_photo);
        // 작은 사진은 이름 바로 앞. 제목은 사진에 닿지 않게 조금 올림
        let (mut photo, mut nx, mut ts) = ((tx as usize, 88), tx, if look.cover.is_some() { 44.0 } else { 42.0 });
        if slot {
            ty = (78.0, 117.0);
            nx = tx + size as f32 + 10.0;
        }
        if slot && look.big_photo {
            (photo, ts) = ((if look.cover.is_some() { X0 as usize + 118 } else { X0 as usize }, 20), 44.0);
            tx = photo.0 as f32 + 122.0;
            nx = tx;
        }
        while width(&look.title, Font::Bold, ts) > X1 as f32 - tx && ts > 18.0 {
            ts -= 1.0;
        }
        base.text(tx - 2.0, ty.0, &fit(&look.title, Font::Bold, ts, X1 as f32 - tx), Font::Bold, ts, ink, Anchor::Left);
        let bpm = format!("{} BPM", bpm_text(scene.bpm));
        let room = X1 as f32 - 292.0 - width(&bpm, Font::Mono, 22.0) - 20.0 - nx;
        let name = |o: &mut Canvas, artist: &str| {
            let mut s2 = 25.0;
            while width(artist, Font::Semi, s2) > room && s2 > 12.0 {
                s2 -= 1.0;
            }
            // 한중일 이름은 굵은 글꼴이 있어 제목 쪽 글꼴을 씀
            let af = if artist.is_ascii() { Font::Semi } else { Font::Bold };
            let s2 = s2.min(if af == Font::Bold { 24.0 } else { 26.0 });
            // 가장 작게 해도 넘치면 뒤를 줄임
            let artist = if s2 <= 12.0 { fit(artist, af, s2, room) } else { artist.to_string() };
            o.text(nx, ty.1, &artist, af, s2, ink2, Anchor::Left);
        };
        if look.parts.is_empty() {
            name(&mut base, &look.artist);
        }
        base.text(X1 as f32 - 292.0, ty.1, &bpm, Font::Mono, 22.0, ink2, Anchor::Right);
        let names = look
            .parts
            .iter()
            .map(|p| {
                let mut o = base.band(0, 134);
                name(&mut o, &p.artist);
                match &p.photo {
                    Some(c) => o.paste_round(c, photo.0, photo.1),
                    // 사진이 없는 파트는 이름의 첫 글자
                    None if slot => {
                        let mut c = Canvas::new(size, size);
                        c.rect(0, 0, size as i32, size as i32, ink2);
                        let one: String = p.artist.trim().chars().take(1).flat_map(char::to_uppercase).collect();
                        let s = size as f32;
                        c.text(s / 2.0, s * 0.685, &one, Font::Bold, s / 2.0, hex("F4F5F6"), Anchor::Mid);
                        o.paste_round(&c, photo.0, photo.1);
                    }
                    None => {}
                }
                (p.t, o)
            })
            .collect();
        base.rect(X0, 134, X1, 138, ink);
        if plain {
            base.rect(X0, H as i32 - 270, X1, H as i32 - 266, ink);
        }

        // 맨 아래: 곡 파형과 배치 지도. 배경이 어두우면 밝은 색으로
        let low = mean(SONG_Y as usize, (MAP_Y + MAP_H) as usize);
        let dark = light(low) < 128.0;
        let white: Rgb = [255.0; 3];
        let (mark, dim_wave, lane) = if dark {
            (hex("F4F5F6"), mix(white, 0.46, low), mix(white, 0.15, low))
        } else {
            (ink, mix(hex("A9B0BA"), 1.0, low), mix(hex("C6CCD3"), 0.55, low))
        };
        let (mut done, mut todo) = (base.clone(), base);
        let hh: Vec<f32> = look.song.iter().map(|v| v * SONG_H as f32 / 2.0 * 0.95).collect();
        for y in 0..SONG_H {
            let d = (y as f32 - (SONG_H as f32 - 1.0) / 2.0).abs() - 0.5;
            for (x, h) in hh.iter().enumerate().take(PW) {
                let m = (h - d).clamp(0.0, 1.0);
                for (o, c) in [(&mut done, mark), (&mut todo, dim_wave)] {
                    let p = o.at(X0 as usize + x, SONG_Y as usize + y);
                    for k in 0..3 {
                        p[k] = (p[k] as f32 * (1.0 - m) + c[k] * m) as u8;
                    }
                }
            }
        }
        let n = scene.rows.len().max(1) as i32;
        let step = (MAP_H / n).min(8);
        for (i, r) in scene.rows.iter().enumerate() {
            // 칸마다 (울린 정도, 그 칸의 클립)
            let mut cv = vec![0.0f32; 8 * PW];
            let mut who = vec![r.clips.first().map_or(0, |c| c.src); PW];
            for c in &r.clips {
                let at = |t: f64| ((t / scene.secs * (8 * PW) as f64) as usize).min(8 * PW - 1);
                cv[at(c.t0)..=at(c.t1)].fill(1.0);
                who[at(c.t0) / 8..=at(c.t1) / 8].fill(c.src);
            }
            let y0 = (MAP_Y + i as i32 * step) as usize;
            for x in 0..PW {
                let c = color(r, who[x]);
                let (on, off) = if dark {
                    let hc = mix(c, 0.72, white);
                    (hc, mix(hc, 0.55, lane))
                } else {
                    (c, mix(c, 0.42, low))
                };
                let k = cv[x * 8..x * 8 + 8].iter().sum::<f32>() / 8.0;
                for (o, c) in [(&mut done, on), (&mut todo, off)] {
                    let x = X0 + x as i32;
                    o.rect(x, y0 as i32, x + 1, y0 as i32 + (step - 2).max(1), mix(c, k, lane));
                }
            }
        }
        let total = mmss(scene.secs);
        Renderer {
            scene,
            show: look.display,
            covers: Default::default(),
            w: W,
            h: H,
            x1: X1,
            pw: PW,
            song_y: SONG_Y,
            map_y: MAP_Y,
            rows_end: H - 271,
            ink, ink2, back, done, todo, mark, strips: Default::default(), heads: Default::default(), total, names }
    }

    pub fn frame_at(&self, t: f64) -> Canvas {
        self.frame(((t * FPS).round().max(0.0) as usize).min(self.scene.frames - 1))
    }

    pub fn frame(&self, n: usize) -> Canvas {
        let s = &self.scene;
        let t = n as f64 / FPS;
        let mut o = self.todo.clone();
        if let Some(j) = self.names.iter().rposition(|p| p.0 <= t + 1e-6) {
            let k = if j > 0 { (t - self.names[j].0 + 1.0 / FPS) / PART_FADE } else { 1.0 };
            if k < 1.0 {
                o.overlay(&self.names[j - 1].1, 0, self.h, 1.0);
            }
            o.overlay(&self.names[j].1, 0, self.h, k as f32);
        }
        let xi = X0 + (t / s.secs * self.pw as f64) as i32;
        for y in self.song_y..self.map_y + MAP_H {
            let i = (y as usize * self.w + X0 as usize) * 4;
            let j = (y as usize * self.w + xi as usize) * 4;
            o.px[i..j].copy_from_slice(&self.done.px[i..j]);
        }
        o.rect(xi - 1, self.song_y - 6, xi + 2, self.map_y + MAP_H + 1, self.mark);
        let (x, y) = (xi as f32 + 0.5, self.song_y as f32 + 0.5);
        o.polygon(&[(x - 8.0, y - 13.0), (x + 8.0, y - 13.0), (x, y - 3.0)], self.mark);

        let mut order: Vec<usize> = (0..s.rows.len()).filter(|&i| s.slot(n, i).alpha > 0.0).collect();
        order.sort_by(|&a, &b| s.slot(n, a).alpha.total_cmp(&s.slot(n, b).alpha));
        for i in order {
            let k = s.slot(n, i);
            let y = k.y.round_ties_even().max(0.0) as usize;
            let row = match s.rows[i].spec.place {
                Place::Speech => self.speech(i, t, y, k.h as usize),
                Place::Group => self.group(i, t, y, k.page),
                Place::Midi => self.midi(i, t, y, k.h as usize, k.page),
                _ => self.row(i, t, y, k.h as usize),
            };
            o.overlay(&row, y, self.rows_end, k.alpha);
        }
        let clock = format!("{} / {}", mmss(t), self.total);
        let y = if self.scene_cover_y() { 117.0 } else { 120.0 };
        o.text(self.x1 as f32, y, &clock, Font::Mono, 28.0, self.ink, Anchor::Right);
        o
    }

    fn scene_cover_y(&self) -> bool {
        self.ink2 != hex("545C68")
    }

    fn row(&self, i: usize, t: f64, y0: usize, h: usize) -> Canvas {
        let s = &self.scene;
        let r = &s.rows[i];
        let mut o = self.back.band(y0.min(self.h - h), h);
        let small = h < 100;
        let ci = r.last(t).unwrap_or(0);
        let c = &r.clips[ci];
        let now = (t >= c.t0 - 1e-3).then(|| Now { t, clip: c, pos: c.e.min(c.a + (t - c.t0) * c.ratio()) });
        let page = s.page_of(c, t.max(c.t0).min(c.t1 - 1e-3));
        let win = r.window(page, s.page(t), ci);
        let pk = &r.src[c.src].1;
        let hd = if small { 28 } else { 36 };
        let tile = h - if small { 12 } else { 18 };
        // 자리가 모자라 줄어든 줄에는 띠를 붙이지 않음
        let chop = !small && h > 118 && r.chops.contains_key(&page) && s.chopped(r, t);
        let wh = if chop { h - 90 } else { 6 + tile - hd };
        let x0 = self.cover(&mut o, i, c.src, hd + wh - 6);
        let pw = (self.x1 - x0) as usize;
        self.head(&mut o, i, c, t, small, hd, now.is_some(), x0);
        let col = color(r, c.src);
        o.rect(x0, 6, x0 + 10, hd as i32 - 2, col);
        let hh: Vec<f32> =
            pk.cols(win.start, win.width, pw).iter().map(|v| v * (wh as f32 / 2.0 - 3.0)).collect();
        let at = |x: usize| win.start + (x as f64 + 0.5) * win.width / pw as f64;
        let (pale, mid) = (hex("F0F1F2"), hex("A9B0BA"));
        let (mut bg, mut fg) = (vec![pale; pw], vec![mid; pw]);
        let spans = r.chops.get(&page).map(|v| chop_spans(v)).unwrap_or_default();
        let shades: Vec<Rgb> = (0..spans.len()).map(|j| shade(col, j, spans.len())).collect();
        for x in 0..pw {
            let p = at(x);
            if chop {
                for (j, (a, b)) in spans.iter().enumerate() {
                    if p >= *a && p < *b {
                        (bg[x], fg[x]) = (mix(pale, 0.72, shades[j]), mix(pale, 0.35, shades[j]));
                    }
                }
            } else if r.chops.get(&page).is_some_and(|v| v.iter().any(|(a, b)| p >= *a && p < *b)) {
                (bg[x], fg[x]) = (mix(pale, 0.74, col), mix(mid, 0.4, col));
            }
            if let Some(n) = &now {
                if p >= c.a && p < c.e {
                    if chop {
                        let k = shades[nearest(&spans, c.a)];
                        (bg[x], fg[x]) = (mix(pale, 0.5, k), k);
                    } else {
                        bg[x] = mix(pale, 0.74, col);
                        let past = win.kind != Kind::Plain || p <= n.pos;
                        fg[x] = if past { col.map(|v| v * 0.92) } else { mix(col, 0.62, [255.0; 3]) };
                    }
                }
            }
        }
        let mut hh = hh;
        if r.spec.reversed {
            // 원래 방향으로 보여 주고 재생선만 거꾸로 가게
            hh.reverse();
            bg.reverse();
            fg.reverse();
        }
        o.wave(x0 as usize, hd, wh, &hh, &bg, &fg);

        if let Some(n) = &now {
            let mut x = x0 as f64 + (n.pos - win.start) / win.width * pw as f64;
            if r.spec.reversed {
                x = (x0 + self.x1) as f64 - x;
            }
            let edge = EDGE * pw as f64;
            if x >= x0 as f64 - edge && x <= self.x1 as f64 + edge {
                let x = x.max(x0 as f64);
                let mut a = 1.0;
                if t > c.t1 && !self.soon(r, c, t) {
                    a = (1.0 - (t - c.t1) / 0.15).max(0.0) as f32;
                }
                if a > 0.0 {
                    let mut z = if a < 1.0 { o.clone() } else { std::mem::replace(&mut o, Canvas::new(0, 0)) };
                    let xi = x as i32;
                    z.rect(xi - 1, hd as i32 - 3, xi + 2, (hd + wh) as i32 + 4, self.ink);
                    let (fx, fy) = (xi as f32 + 0.5, hd as f32 + 0.5);
                    z.polygon(&[(fx - 7.0, fy - 8.0), (fx + 7.0, fy - 8.0), (fx, fy + 1.0)], self.ink);
                    if a < 1.0 { o.overlay(&z, 0, h, a) } else { o = z }
                }
            }
        }
        if chop {
            self.strip(&mut o, i, c.src, now.as_ref(), page, &win, hd + wh, &spans, &shades, x0);
        }
        o
    }

    /// 재생선 하나: 위쪽 세모와 선. 세기 a
    fn needle(&self, o: &mut Canvas, x: f64, y0: usize, y1: usize, a: f32) {
        if a <= 0.0 {
            return;
        }
        let mut z = o.clone();
        let xi = x as i32;
        z.rect(xi - 1, y0 as i32 - 3, xi + 2, y1 as i32 + 4, self.ink);
        let (fx, fy) = (xi as f32 + 0.5, y0 as f32 + 0.5);
        z.polygon(&[(fx - 7.0, fy - 8.0), (fx + 7.0, fy - 8.0), (fx, fy + 1.0)], self.ink);
        let h = o.h;
        o.overlay(&z, 0, h, a);
    }

    /// 가끔 나오는 대사: 그때만 크게
    fn speech(&self, i: usize, t: f64, y0: usize, h: usize) -> Canvas {
        let r = &self.scene.rows[i];
        let mut o = self.back.band(y0.min(self.h - h), h);
        let Some((ci, pos, k)) = r.voice_now(None, t, self.scene.beat()) else { return o };
        let c = &r.clips[ci];
        let (hd, col, pale, mid) = (36, color(r, c.src), hex("F0F1F2"), hex("A9B0BA"));
        let (s0, sw) = r.voice_window(c.src, 0.01);
        let wh = h - 50;
        let x0 = self.cover(&mut o, i, c.src, hd + 2 + wh - 6);
        let pw = (self.x1 - x0) as usize;
        self.head(&mut o, i, c, t, false, hd, true, x0);
        o.rect(x0, 6, x0 + 10, hd as i32 - 2, col);
        let hh: Vec<f32> = r.src[c.src].1.cols(s0, sw, pw).iter().map(|v| v * (wh as f32 / 2.0 - 3.0)).collect();
        let (mut bg, mut fg) = (vec![pale; pw], vec![mid; pw]);
        for x in 0..pw {
            let p = s0 + (x as f64 + 0.5) * sw / pw as f64;
            if p >= c.a && p < c.e {
                bg[x] = mix(pale, 0.76, col);
                fg[x] = if p <= pos { col.map(|v| v * 0.95) } else { mix(pale, 0.36, col) };
            }
        }
        o.wave(x0 as usize, hd + 2, wh, &hh, &bg, &fg);
        self.needle(&mut o, x0 as f64 + (pos - s0) / sw * pw as f64, hd + 2, hd + 2 + wh, k);
        o
    }

    /// 자주 쓰는 대사: 이 8마디에 쓰이는 것만 나란히, 아래에 순서대로 이은 띠
    fn group(&self, i: usize, t: f64, y0: usize, page: usize) -> Canvas {
        let s = &self.scene;
        let r = &s.rows[i];
        let empty = Default::default();
        let cards = r.cards.get(&page).unwrap_or(&empty);
        let h = (cards.height() as usize).max(1);
        let mut o = self.back.band(y0.min(self.h - h), h);
        if cards.who.is_empty() {
            return o;
        }
        let (pale, mid) = (hex("F0F1F2"), hex("A9B0BA"));
        let last = r.src.len() - 1;
        let x0 = self.cover(&mut o, i, last, 30);
        self.head(&mut o, i, &Clip { src: last, ..r.clips[0].clone() }, t, false, 36, true, x0);
        o.rect(x0, 6, x0 + 10, 34, color(r, last));
        let (a0, len) = (s.pages[page], s.page_secs());
        let xp = X0 as f64 + (t - a0) / len * self.pw as f64;
        let n = cards.who.len();
        let w = (self.pw as f64 - 14.0 * (n as f64 - 1.0)) / n as f64;
        let (y, ch) = (62usize, CARD_H as usize);
        let sy = y + ch + 20;
        let mut needles = vec![];
        for (j, &f) in cards.who.iter().enumerate() {
            let x = X0 as f64 + j as f64 * (w + 14.0);
            let (cw, c) = (w as usize, color(r, f));
            let title = &r.src[f].0.title;
            let mut fs = 17.0;
            while width(title, Font::Bold, fs) > w as f32 && fs > 9.0 {
                fs -= 1.0;
            }
            o.text(x as f32, 56.0, &fit(title, Font::Bold, fs, w as f32), Font::Bold, fs, self.ink2, Anchor::Left);
            let (s0, sw) = r.voice_window(f, 0.02);
            let now = r.voice_now(Some(f), t, s.beat());
            let hh: Vec<f32> = r.src[f].1.cols(s0, sw, cw).iter().map(|v| v * (ch as f32 / 2.0 - 3.0)).collect();
            let (mut bg, mut fg) = (vec![pale; cw], vec![mid; cw]);
            for k in 0..cw {
                let p = s0 + (k as f64 + 0.5) * sw / cw as f64;
                if cards.used.iter().map(|&u| &r.clips[u]).any(|q| q.src == f && p >= q.a && p < q.e) {
                    (bg[k], fg[k]) = (mix(pale, 0.78, c), mix(pale, 0.4, c));
                }
                if let Some((q, _, a)) = now {
                    if a > 0.0 && p >= r.clips[q].a && p < r.clips[q].e {
                        (bg[k], fg[k]) = (mix(pale, 0.66, c), mix(pale, 0.12, c));
                    }
                }
            }
            o.wave(x as usize, y, ch, &hh, &bg, &fg);
            if let Some((_, pos, a)) = now.filter(|x| x.2 > 0.0) {
                needles.push((x + (pos - s0) / sw * cw as f64, a));
            }
        }
        for (j, lane) in cards.lanes.iter().enumerate() {
            let ly = sy + j * (LANE_H + LANE_GAP) as usize;
            o.rect(X0, ly as i32, self.x1, ly as i32 + LANE_H, pale);
            for (k, &q) in lane.iter().enumerate() {
                let q = &r.clips[q];
                let next = lane.get(k + 1).map_or(1e9, |&x| r.clips[x].t0);
                let (u0, u1) = (q.t0.max(a0), q.t1.min(a0 + len).min(next));
                if u1 <= u0 {
                    continue;
                }
                let at = |u: f64| (X0 as f64 + (u - a0) / len * self.pw as f64) as usize;
                let xa = at(u0).min(self.x1 as usize - 2);
                let xb = at(u1).max(xa + 2).min(self.x1 as usize);
                let (c, rt) = (color(r, q.src), q.ratio());
                let hh: Vec<f32> = r.src[q.src]
                    .1
                    .cols(q.a + (u0 - q.t0) * rt, (u1 - u0) * rt, xb - xa)
                    .iter()
                    .map(|v| v * (LANE_H as f32 / 2.0 - 3.0))
                    .collect();
                let (bg, fg): (Vec<Rgb>, Vec<Rgb>) = (xa..xb)
                    .map(|x| {
                        if x as f64 <= xp { (mix(pale, 0.6, c), c.map(|v| v * 0.95)) } else { (mix(pale, 0.78, c), mix(pale, 0.42, c)) }
                    })
                    .unzip();
                o.wave(xa, ly, LANE_H as usize, &hh, &bg, &fg);
            }
        }
        let se = sy + cards.lanes.len() * (LANE_H + LANE_GAP) as usize - LANE_GAP as usize;
        let inside = xp >= X0 as f64 && xp <= self.x1 as f64;
        for (x, a) in needles {
            if inside {
                let mut z = o.clone();
                z.line((x as f32 + 0.5, (y + ch) as f32 + 3.5), (xp as f32 + 0.5, sy as f32 - 4.5), 2.0, self.ink);
                o.overlay(&z, 0, h, a);
            }
            self.needle(&mut o, x, y, y + ch, a);
        }
        if inside {
            o.rect(xp as i32 - 1, sy as i32 - 5, xp as i32 + 2, se as i32 + 4, self.ink);
        }
        let bars = self.scene.bars as i32;
        for j in 1..bars {
            let x = X0 + j * self.pw as i32 / bars;
            o.rect(x, se as i32, x + 1, se as i32 + 5, hex("545C68"));
        }
        o
    }

    /// 피아노롤: 이 화면의 음을 가로는 박, 세로는 음 높이로
    fn midi(&self, i: usize, t: f64, y0: usize, h: usize, page: usize) -> Canvas {
        let s = &self.scene;
        let r = &s.rows[i];
        let mut o = self.back.band(y0.min(self.h - h), h);
        let hd = 36;
        let wh = h - 12 - hd;
        let x0 = self.cover(&mut o, i, 0, hd + wh - 6);
        let pw = (self.x1 - x0) as f64;
        let c = &r.clips[r.last(t).unwrap_or(0)];
        self.head(&mut o, i, &Clip { src: 0, ..c.clone() }, t, false, hd, true, x0);
        o.rect(x0, 6, x0 + 10, hd as i32 - 2, color(r, 0));

        let (a0, len) = (s.pages[page], s.page_secs());
        let here: Vec<&(NoteBar, usize)> = r.spec.notes.iter().filter(|n| n.0.t1 > a0 + 1e-6 && n.0.t0 < a0 + len - 1e-6).collect();
        // 이 화면에 나오는 음 높이에 맞춤. 한 옥타브보다 좁으면 그만큼은 보이게
        let keys = |v: &mut dyn Iterator<Item = u16>| v.fold((i32::MAX, i32::MIN), |a, k| (a.0.min(k as i32), a.1.max(k as i32)));
        let (mut lo, mut hi) = if here.is_empty() {
            keys(&mut r.spec.notes.iter().map(|n| n.0.key))
        } else {
            keys(&mut here.iter().map(|n| n.0.key))
        };
        while hi - lo < 13 {
            (lo, hi) = (lo - 1, hi + 1);
        }
        (lo, hi) = (lo - 1, hi + 1);
        let ph = wh as f64 / (hi - lo + 1) as f64;
        let top = |k: i32| hd as f64 + (hi - k) as f64 * ph;
        let (pale, dark, line) = (hex("F0F1F2"), hex("E3E6EA"), hex("CBD0D7"));
        let end = (hd + wh) as i32;
        o.rect(x0, hd as i32, self.x1, end, pale);
        for k in lo..=hi {
            // 검은 건반 자리. 너무 촘촘하면 옥타브 금만
            if ph >= 3.0 && [1, 3, 6, 8, 10].contains(&k.rem_euclid(12)) {
                o.rect(x0, top(k).round() as i32, self.x1, top(k - 1).round() as i32, dark);
            }
            if k.rem_euclid(12) == 0 && k > lo {
                let y = top(k - 1).round() as i32;
                o.rect(x0, y, self.x1, y + 1, line);
            }
        }
        let at = |u: f64| x0 as f64 + ((u - a0) / len).clamp(0.0, 1.0) * pw;
        for j in 1..s.bars {
            let x = (x0 as f64 + j as f64 * pw / s.bars as f64) as i32;
            o.rect(x, hd as i32, x + 1, end, line);
        }
        let xp = at(t);
        for (n, src) in here {
            let col = color(r, *src);
            // 이어진 같은 음이 붙어 보이지 않게 끝을 한 칸 비움
            let (xa, xb) = (at(n.t0).round() as i32, at(n.t1).round() as i32);
            let xb = (xb - 1).max(xa + 2).min(self.x1);
            let nh = (if ph >= 5.0 { ph - 1.0 } else { ph }).max(3.0);
            let y = (top(n.key as i32) + (ph - nh) / 2.0).round() as i32;
            let yb = (y + nh.round() as i32).min(end);
            let sounding = t >= n.t0 && t < n.t1;
            o.rect(xa, y, xb, yb, mix(col, if sounding { 0.62 } else { 0.42 }, [255.0; 3]));
            if t >= n.t0 {
                o.rect(xa, y, (xp as i32).clamp(xa, xb).max(if sounding { xa + 1 } else { xb }), yb, col.map(|v| v * 0.92));
            }
        }
        let x = x0 as f64 + (t - a0) / len * pw;
        if x >= x0 as f64 && x <= self.x1 as f64 {
            self.needle(&mut o, x, hd, hd + wh, 1.0);
        }
        o
    }

    /// 줄 왼쪽에 커버를 놓고, 제목과 파형이 시작할 자리를 돌려줌. 커버가 없으면 왼쪽 끝 그대로
    fn cover(&self, o: &mut Canvas, i: usize, src: usize, size: usize) -> i32 {
        let Some(c) = self.scene.rows[i].src[src].0.cover.as_ref().filter(|_| self.show.cover) else { return X0 };
        let key = (i, src, size);
        let hit = self.covers.read().unwrap().get(&key).cloned();
        let c = hit.unwrap_or_else(|| {
            let small = Arc::new(c.resized(size, size));
            self.covers.write().unwrap().insert(key, small.clone());
            small
        });
        o.paste(&c, X0 as usize, 6);
        X0 + size as i32 + if size < 40 { 8 } else { 12 }
    }

    /// 1박 안에 다음 조각이 나오면 재생선을 지우지 않음
    fn soon(&self, r: &Row, c: &Clip, t: f64) -> bool {
        r.next_start(t).is_some_and(|n| n - c.t1 <= self.scene.beat() + 0.01)
    }

    /// 제목, 아티스트, 피치, BPM, 라벨
    #[allow(clippy::too_many_arguments)]
    fn head(&self, o: &mut Canvas, i: usize, c: &Clip, t: f64, small: bool, hd: usize, live: bool, x0: i32) {
        let s = &self.scene;
        let r = &s.rows[i];
        let flash = if live { (8.0 * (1.0 - (t - r.entered(t)) / 0.6)).max(0.0).round_ties_even() as i32 } else { 0 };
        let pitch = r.spec.pitch.unwrap_or_else(|| {
            c.pitches.iter().rev().find(|p| p.0 <= t + 1e-3).unwrap_or(&c.pitches[0]).1
        });
        let orig = r.spec.orig_bpm.unwrap_or(s.bpm / c.ratio());
        let key = HeadKey {
            row: i,
            x0,
            src: c.src,
            label: r.src[c.src].0.label(c).to_string(),
            small,
            pitch,
            bpm10: orig.round() as i64,
            flash,
        };
        let hit = self.heads.read().unwrap().get(&key).cloned();
        let head = hit.unwrap_or_else(|| {
            let h = Arc::new(self.draw_head(r, &key, orig, hd));
            keep(&self.heads, key, h.clone());
            h
        });
        // 투명한 바탕에 그려 둔 글을 배경 위에 얹음
        let (_, ink, alpha) = &*head;
        for ((d, s), a) in o.px.chunks_exact_mut(4).zip(ink.px.chunks_exact(4)).zip(alpha) {
            if *a > 0 {
                let a = *a as f32 / 255.0;
                for k in 0..3 {
                    d[k] = (d[k] as f32 * (1.0 - a) + s[k] as f32 * a) as u8;
                }
            }
        }
    }

    fn draw_head(&self, r: &Row, key: &HeadKey, orig: f64, hd: usize) -> (usize, Canvas, Vec<u8>) {
        // 검은 바탕과 흰 바탕에 같은 것을 그려 투명도를 되찾음
        let on = |v: f32| {
            let mut z = Canvas::new(self.w, hd);
            z.rect(0, 0, self.w as i32, hd as i32, [v; 3]);
            self.write_head(&mut z, r, key, orig);
            z
        };
        let (b, w) = (on(0.0), on(255.0));
        let mut ink = Canvas::new(self.w, hd);
        let mut alpha = vec![0u8; self.w * hd];
        for (i, a) in alpha.iter_mut().enumerate() {
            let (p, q) = (&b.px[i * 4..i * 4 + 3], &w.px[i * 4..i * 4 + 3]);
            let d = (0..3).map(|k| q[k].saturating_sub(p[k]) as i32).max().unwrap();
            *a = (255 - d) as u8;
            if *a > 0 {
                for k in 0..3 {
                    ink.px[i * 4 + k] = (p[k] as f32 * 255.0 / *a as f32).min(255.0) as u8;
                }
            }
        }
        (hd, ink, alpha)
    }

    fn write_head(&self, o: &mut Canvas, r: &Row, key: &HeadKey, orig: f64) {
        let sm = key.small;
        let pick = |a: f32, b: f32| if sm { a } else { b };
        let (ink, white, col) = (self.ink, [255.0; 3], color(r, key.src));
        let by = pick(20.0, 26.0);
        let (ms, bs) = (pick(14.0, 18.0), pick(12.0, 15.0));
        let (x1, box0, box1) = (self.x1 as f32, by - pick(14.0, 18.0), by + pick(4.0, 5.0));
        let mut right = x1;
        if !key.label.is_empty() && self.show.label {
            // 직접 쓴 긴 라벨이 제목 자리를 다 차지하지 않게
            let label = &fit(&key.label, Font::Bold, bs, (x1 - key.x0 as f32) * 0.35);
            let cw = width(label, Font::Bold, bs) + 14.0;
            o.rect((x1 - cw) as i32, box0 as i32, self.x1, box1 as i32, col);
            o.text(x1 - cw / 2.0, by - pick(1.0, 2.0), label, Font::Bold, bs, white, Anchor::Mid);
            right = x1 - cw - 14.0;
        }
        if r.spec.meta && (self.show.pitch || self.show.bpm) {
            let (a, b) = crate::analyze::tempo_pair(self.scene.bpm, self.scene.bpm / orig);
            let mut put = |s: &str, x: &mut f32, gap: f32| {
                o.text(*x, by, s, Font::Mono, ms, ink, Anchor::Right);
                *x -= width(s, Font::Mono, ms) + gap;
            };
            let mut arrow = None;
            if self.show.bpm {
                put(&bpm_text(b), &mut right, 8.0);
                arrow = Some(right);
                right -= 28.0;
                put(&format!("{}", a.round()), &mut right, 16.0);
            }
            if self.show.pitch {
                put(&pitch_text(key.pitch), &mut right, 16.0);
            }
            if let Some(ax) = arrow {
                o.rect((ax - 20.0) as i32, by as i32 - 7, (ax - 2.0) as i32, by as i32 - 5, ink);
                o.polygon(&[(ax + 0.5, by - 5.5), (ax - 7.5, by - 10.5), (ax - 7.5, by - 0.5)], ink);
            }
        }
        let x0 = key.x0 as f32 + 24.0;
        let reversed = r.spec.reversed && self.show.reverse;
        let rev_w = if reversed { width("REVERSE", Font::Bold, bs) + 34.0 } else { 0.0 };
        let room = right - x0 - rev_w - if reversed { 12.0 } else { 0.0 };
        let Face { title, artist, .. } = &r.src[key.src].0;
        let (mut ts, mut aw_size) = (pick(19.0, 27.0), pick(13.0, 16.0));
        let mut aw = width(artist, Font::Semi, aw_size);
        while width(title, Font::Bold, ts) + aw + 14.0 > room && ts > 13.0 {
            ts -= 1.0;
        }
        while width(title, Font::Bold, ts) + aw + 14.0 > room && aw_size > 10.0 {
            aw_size -= 1.0;
            aw = width(artist, Font::Semi, aw_size);
        }
        // 가장 작게 해도 넘치면 피치와 BPM 을 덮지 않게 뒤를 줄임
        let (mut title, mut artist) = (title.clone(), artist.clone());
        if width(&title, Font::Bold, ts) + aw + 12.0 > room {
            let rest = (room - 12.0 - width(&title, Font::Bold, ts)).max(room * 0.3);
            artist = fit(&artist, Font::Semi, aw_size, rest);
            aw = width(&artist, Font::Semi, aw_size);
            title = fit(&title, Font::Bold, ts, room - 12.0 - aw);
        }
        let (title, artist) = (&title, &artist);
        // 막 나온 줄은 제목이 잠깐 줄의 색으로 빛남
        let tc = mix(col, key.flash as f32 / 8.0, ink);
        o.text(x0, by, title, Font::Bold, ts, tc, Anchor::Left);
        let xa = x0 + width(title, Font::Bold, ts) + 12.0;
        o.text(xa, by, artist, Font::Semi, aw_size, hex("33383F"), Anchor::Left);
        if reversed {
            let xr = if aw > 0.0 { xa + aw + 12.0 } else { xa };
            o.rect(xr as i32, box0 as i32, (xr + rev_w) as i32 + 1, box1 as i32, ink);
            let ym = (box0 + box1) / 2.0;
            o.polygon(&[(xr + 8.0, ym), (xr + 17.0, ym - 5.0), (xr + 17.0, ym + 5.0)], white);
            o.text(xr + 23.0, by - pick(1.0, 2.0), "REVERSE", Font::Bold, bs, white, Anchor::Left);
        }
    }

    /// 조각 띠: 이 화면의 조각들을 곡 순서대로 이어 붙인 8마디
    #[allow(clippy::too_many_arguments)]
    fn strip(&self, o: &mut Canvas, i: usize, src: usize, now: Option<&Now>, page: usize, win: &Window, y0: usize, ss: &[(f64, f64)], sh: &[Rgb], x0: i32) {
        let s = &self.scene;
        let r = &s.rows[i];
        let (a0, len) = (s.pages[page], s.page_secs());
        let key = (i, page);
        let hit = self.strips.read().unwrap().get(&key).cloned();
        let pair = hit.unwrap_or_else(|| {
            let p = Arc::new(self.base_strip(r, src, a0, len, ss, sh));
            keep(&self.strips, key, p.clone());
            p
        });
        let y = y0 + 14;
        let Some(n) = now else { return };
        let xp = (n.t - a0) / len * self.pw as f64;
        let k = xp.clamp(0.0, self.pw as f64) as usize;
        for row in 0..STRIP_H {
            let d = ((y + row) * self.w + X0 as usize) * 4;
            let q = row * self.pw * 4;
            o.px[d..d + k * 4].copy_from_slice(&pair.0.px[q..q + k * 4]);
            o.px[d + k * 4..d + self.pw * 4].copy_from_slice(&pair.1.px[q + k * 4..q + self.pw * 4]);
        }
        let y = y as i32;
        let bars = self.scene.bars as i32;
        for j in 1..bars {
            let x = X0 + j * self.pw as i32 / bars;
            o.rect(x, y + STRIP_H as i32, x + 1, y + STRIP_H as i32 + 4, hex("545C68"));
        }
        let pw = (self.x1 - x0) as usize;
        // 번호는 위쪽 원곡 파형에만
        for (j, (a, b)) in ss.iter().enumerate() {
            let at = |v: f64| x0 as f64 + (v - win.start) / win.width * pw as f64;
            let (mut xa, mut xb) = (at(*a), at(*b));
            if r.spec.reversed {
                (xa, xb) = ((x0 + self.x1) as f64 - xb, (x0 + self.x1) as f64 - xa);
            }
            if xb - xa >= 12.0 && xa >= x0 as f64 {
                o.text(xa.floor() as f32 + 3.0, 48.0, &(j + 1).to_string(), Font::Mono, 12.0, self.ink, Anchor::Left);
            }
        }
        if (0.0..=self.pw as f64).contains(&xp) {
            let x = X0 as f64 + xp;
            let c = n.clip;
            if n.t < c.t1 || self.soon(r, c, n.t) {
                let mut xs = x0 as f64 + (n.pos - win.start) / win.width * pw as f64;
                if r.spec.reversed {
                    xs = (x0 + self.x1) as f64 - xs;
                }
                if xs >= x0 as f64 && xs <= self.x1 as f64 {
                    o.line((xs as f32 + 0.5, y0 as f32 + 3.5), (x as f32 + 0.5, y as f32 - 0.5), 2.0, self.ink);
                }
            }
            o.rect(x as i32 - 1, y - 2, x as i32 + 2, y + STRIP_H as i32 + 3, self.ink);
        }
    }

    fn base_strip(&self, r: &Row, src: usize, a0: f64, len: f64, ss: &[(f64, f64)], sh: &[Rgb]) -> (Canvas, Canvas) {
        let pk = &r.src[src].1;
        let pale = hex("F0F1F2");
        let all: Vec<f32> = ss.iter().flat_map(|(a, b)| pk.cols(*a, b - a, 60)).collect();
        let top = percentile(&all, 97.0).max(0.1);
        let make = |past: bool| {
            let mut o = Canvas::new(self.pw, STRIP_H);
            o.rect(0, 0, self.pw as i32, STRIP_H as i32, pale);
            for c in &r.clips {
                if c.t1 <= a0 || c.t0 >= a0 + len {
                    continue;
                }
                let (u0, u1) = (c.t0.max(a0), c.t1.min(a0 + len));
                let at = |u: f64| ((u - a0) / len * self.pw as f64).round_ties_even() as usize;
                let xa = at(u0).min(self.pw - 1);
                let w = at(u1).max(xa + 1) - xa;
                let k = sh[nearest(ss, c.a)];
                let rt = c.ratio();
                let hh: Vec<f32> = pk
                    .cols(c.a + (u0 - c.t0) * rt, (u1 - u0) * rt, w)
                    .iter()
                    .map(|v| (v / top).min(1.0) * (STRIP_H as f32 / 2.0 - 3.0))
                    .collect();
                let (b, f) = if past {
                    (mix(pale, 0.58, k), k.map(|v| v * 0.95))
                } else {
                    (mix(pale, 0.76, k), mix(pale, 0.4, k))
                };
                o.wave(xa, 0, STRIP_H, &hh, &vec![b; w], &vec![f; w]);
                if w > 4 {
                    o.rect(xa as i32, 0, xa as i32 + 1, STRIP_H as i32, pale);
                }
            }
            o
        };
        (make(true), make(false))
    }

    /// 재생선이 창 밖으로 나가는 프레임을 찾음: (초, 줄, 벗어난 정도)
    pub fn check(&self) -> Vec<(f64, usize, f64)> {
        let s = &self.scene;
        let mut bad = vec![];
        for n in 0..s.frames {
            let t = n as f64 / FPS;
            for (i, r) in s.rows.iter().enumerate().filter(|(_, r)| !matches!(r.spec.place, Place::Speech | Place::Group | Place::Midi)) {
                let Some(ci) = r.playing(t).filter(|_| s.slot(n, i).alpha > 0.0) else { continue };
                let c = &r.clips[ci];
                let w = r.window(s.page_of(c, t.min(c.t1 - 1e-3)), s.page(t), ci);
                let x = (c.a + (t - c.t0) * c.ratio() - w.start) / w.width;
                // 반 픽셀은 봐줌
                if !(-EDGE..=1.0 + EDGE).contains(&x) {
                    bad.push((t, i, x));
                }
            }
        }
        bad
    }
}

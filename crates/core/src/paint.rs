//! 그림판과 글자. 색은 0~255, 알파는 늘 255 인 RGBA 입니다.

use rustybuzz::{ttf_parser, Face, UnicodeBuffer};
use std::sync::OnceLock;
use tiny_skia::{FillRule, Mask, Paint, PathBuilder, PixmapMut, Transform};

pub type Rgb = [f32; 3];

pub fn hex(s: &str) -> Rgb {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    [(v >> 16 & 255) as f32, (v >> 8 & 255) as f32, (v & 255) as f32]
}
/// a 를 k 만큼, b 를 나머지만큼
pub fn mix(a: Rgb, k: f32, b: Rgb) -> Rgb {
    std::array::from_fn(|i| a[i] * k + b[i] * (1.0 - k))
}
fn px(c: Rgb) -> [u8; 4] {
    [c[0] as u8, c[1] as u8, c[2] as u8, 255]
}

/// 그림 파일 열기. 확장자가 틀려도 내용으로 알아보고, 휴대폰 사진은 찍은 방향대로 세우고, 비치는 곳은 흰색으로
pub fn open_image(p: &std::path::Path) -> Option<image::RgbaImage> {
    use image::ImageDecoder;
    let mut d = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut i = image::DynamicImage::from_decoder(d).ok()?;
    i.apply_orientation(turn);
    let mut i = i.into_rgba8();
    for p in i.pixels_mut().filter(|p| p[3] < 255) {
        let a = p[3] as u32;
        for k in 0..3 {
            p[k] = ((p[k] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    Some(i)
}

#[derive(Clone, PartialEq)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}
impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Canvas({}x{})", self.w, self.h)
    }
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![255; w * h * 4] }
    }
    /// 세로로 y..y+h 만 베낌
    pub fn band(&self, y: usize, h: usize) -> Canvas {
        let row = self.w * 4;
        Canvas { w: self.w, h, px: self.px[y * row..(y + h) * row].to_vec() }
    }
    pub fn at(&mut self, x: usize, y: usize) -> &mut [u8] {
        let i = (y * self.w + x) * 4;
        &mut self.px[i..i + 4]
    }

    /// x0..x1, y0..y1 (끝은 빼고). 밖은 잘라 냄
    pub fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb) {
        let cl = |v: i32, m: usize| v.clamp(0, m as i32) as usize;
        let (x0, x1, y0, y1) = (cl(x0, self.w), cl(x1, self.w), cl(y0, self.h), cl(y1, self.h));
        if x0 >= x1 {
            return;
        }
        let p = px(c);
        for y in y0..y1 {
            self.px[(y * self.w + x0) * 4..(y * self.w + x1) * 4].chunks_exact_mut(4).for_each(|d| d.copy_from_slice(&p));
        }
    }

    pub fn polygon(&mut self, pts: &[(f32, f32)], c: Rgb) {
        let mut b = PathBuilder::new();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 { b.move_to(p.0, p.1) } else { b.line_to(p.0, p.1) }
        }
        b.close();
        if let Some(p) = b.finish() {
            self.fill(&p, c, 1.0);
        }
    }

    /// 굵기 w 의 곧은 선
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: Rgb) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let d = dx.hypot(dy).max(1e-3);
        let (nx, ny) = (-dy / d * w / 2.0, dx / d * w / 2.0);
        self.polygon(&[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)], c);
    }

    fn fill(&mut self, p: &tiny_skia::Path, c: Rgb, alpha: f32) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(c[0] as u8, c[1] as u8, c[2] as u8, (alpha * 255.0).round() as u8);
        paint.anti_alias = true;
        if let Some(mut m) = PixmapMut::from_bytes(&mut self.px, self.w as u32, self.h as u32) {
            m.fill_path(p, &paint, FillRule::Winding, Transform::identity(), None::<&Mask>);
        }
    }

    /// 가운데가 기준인 파형. hh 는 칸마다의 반높이, bg 와 fg 는 칸마다의 색
    pub fn wave(&mut self, x0: usize, y0: usize, h: usize, hh: &[f32], bg: &[Rgb], fg: &[Rgb]) {
        let mid = (h as f32 - 1.0) / 2.0;
        for y in 0..h {
            let d = (y as f32 - mid).abs() - 0.5;
            let i = ((y0 + y) * self.w + x0) * 4;
            let row = &mut self.px[i..i + hh.len() * 4];
            for (((p, h), b), f) in row.chunks_exact_mut(4).zip(hh).zip(bg).zip(fg) {
                let m = (h - d).clamp(0.0, 1.0);
                for k in 0..3 {
                    p[k] = (b[k] * (1.0 - m) + f[k] * m) as u8;
                }
            }
        }
    }

    /// src 를 y 자리에 a 만큼 섞어 얹음. bottom 아래로는 넘지 않음
    pub fn overlay(&mut self, src: &Canvas, y: usize, bottom: usize, a: f32) {
        let n = src.h.min(bottom.min(self.h).saturating_sub(y)) * self.w * 4;
        let at = y * self.w * 4;
        let dst = &mut self.px[at..at + n];
        if a >= 1.0 {
            dst.copy_from_slice(&src.px[..n]);
        } else {
            for (d, s) in dst.iter_mut().zip(&src.px[..n]) {
                *d = (*s as f32 * a + *d as f32 * (1.0 - a)).round() as u8;
            }
        }
    }

    pub fn resized(&self, w: usize, h: usize) -> Canvas {
        let i = image::RgbaImage::from_raw(self.w as u32, self.h as u32, self.px.clone()).expect("size");
        Canvas { w, h, px: image::imageops::resize(&i, w as u32, h as u32, image::imageops::FilterType::Lanczos3).into_raw() }
    }
    /// 그림 파일의 가운데를 정사각형으로 잘라 size 로 맞춤. 비치는 곳은 흰색
    pub fn square(p: &std::path::Path, size: usize) -> Option<Canvas> {
        let i = open_image(p)?;
        let n = i.width().min(i.height());
        let i = image::imageops::crop_imm(&i, (i.width() - n) / 2, (i.height() - n) / 2, n, n).to_image();
        Some(Canvas { w: n as usize, h: n as usize, px: i.into_raw() }.resized(size, size))
    }

    pub fn paste(&mut self, src: &Canvas, x: usize, y: usize) {
        for r in 0..src.h.min(self.h - y) {
            let i = ((y + r) * self.w + x) * 4;
            self.px[i..i + src.w * 4].copy_from_slice(&src.px[r * src.w * 4..(r + 1) * src.w * 4]);
        }
    }

    /// 동그랗게 오려 붙임. 가장자리는 매끄럽게
    pub fn paste_round(&mut self, src: &Canvas, x: usize, y: usize) {
        let r = src.w as f32 / 2.0;
        for j in 0..src.h {
            for i in 0..src.w {
                let d = (i as f32 + 0.5 - r).hypot(j as f32 + 0.5 - r);
                let k = (r - d + 0.5).clamp(0.0, 1.0);
                let s = (j * src.w + i) * 4;
                let p = self.at(x + i, y + j);
                for c in 0..3 {
                    p[c] = (src.px[s + c] as f32 * k + p[c] as f32 * (1.0 - k)).round() as u8;
                }
            }
        }
    }

    pub fn text(&mut self, x: f32, y: f32, s: &str, f: Font, size: f32, c: Rgb, a: Anchor) {
        let run = shape(s, f, size);
        let x = match a {
            Anchor::Left => x,
            Anchor::Right => x - run.width,
            Anchor::Mid => x - run.width / 2.0,
        };
        let mut b = PathBuilder::new();
        for g in &run.glyphs {
            faces()[g.face].outline_glyph(
                ttf_parser::GlyphId(g.id),
                &mut Pen { b: &mut b, x: x + g.x, y: y - g.y, k: g.scale },
            );
        }
        if let Some(p) = b.finish() {
            self.fill(&p, c, 1.0);
        }
    }

    pub fn png(&self) -> Vec<u8> {
        use image::ImageEncoder;
        let mut o = vec![];
        let rgb: Vec<u8> = self.px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        image::codecs::png::PngEncoder::new(&mut o)
            .write_image(&rgb, self.w as u32, self.h as u32, image::ExtendedColorType::Rgb8)
            .expect("png");
        o
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    /// 큰 제목
    Bold,
    /// 아티스트
    Semi,
    Mono,
}
#[derive(Clone, Copy)]
pub enum Anchor {
    Left,
    Right,
    Mid,
}

// 순서: 굵은 제목, 아티스트, 숫자, 일본어 굵게/보통, 한국어 굵게/보통, 중국어(간체) 굵게/보통
static FACES: OnceLock<Vec<Face<'static>>> = OnceLock::new();
fn faces() -> &'static [Face<'static>] {
    FACES.get_or_init(|| {
        const BOLD: &[u8] = include_bytes!("../../../assets/fonts/NotoSansCJK-Bold.ttc");
        const REG: &[u8] = include_bytes!("../../../assets/fonts/NotoSansCJK-Regular.ttc");
        let f = |b: &'static [u8], i| Face::from_slice(b, i).expect("font");
        vec![
            f(include_bytes!("../../../assets/fonts/Archivo-ExtraBold.ttf"), 0),
            f(include_bytes!("../../../assets/fonts/Archivo-SemiBold.ttf"), 0),
            f(include_bytes!("../../../assets/fonts/DMMono-Medium.ttf"), 0),
            f(BOLD, 0),
            f(REG, 0),
            f(BOLD, 1),
            f(REG, 1),
            f(BOLD, 2),
            f(REG, 2),
        ]
    })
}

/// 글 전체를 한 글꼴로 씁니다. 라틴 글꼴에 없는 글자가 하나라도 있으면 한중일 글꼴로,
/// 한글이 있으면 한국어 모양, 아니면 일본어 모양
fn pick(s: &str, f: Font) -> usize {
    let latin = match f {
        Font::Bold => 0,
        Font::Semi => 1,
        Font::Mono => 2,
    };
    let has = |i: usize| s.chars().all(|c| faces()[i].glyph_index(c).is_some());
    if has(latin) {
        return latin;
    }
    let reg = (f != Font::Bold) as usize;
    let hangul = s.chars().any(|c| matches!(c as u32, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F));
    let order = if hangul { [5, 3, 7] } else { [3, 5, 7] };
    order.into_iter().map(|b| b + reg).find(|&i| has(i)).unwrap_or(order[0] + reg)
}

struct Glyph {
    face: usize,
    id: u16,
    x: f32,
    y: f32,
    scale: f32,
}
struct Run {
    glyphs: Vec<Glyph>,
    width: f32,
}

fn shape(s: &str, f: Font, size: f32) -> Run {
    let face = pick(s, f);
    let mut run = Run { glyphs: vec![], width: 0.0 };
    if s.chars().all(|c| faces()[face].glyph_index(c).is_some()) {
        add(&mut run, s, face, size);
        return run;
    }
    // 한 글꼴에 다 있지 않으면 없는 글자만 다른 글꼴로. 어디에도 없는 글자(그림 글자 등)는 뺌
    let reg = if f == Font::Bold { [0, 3, 5, 7] } else { [1, 4, 6, 8] };
    let find = |c: char| std::iter::once(face).chain(reg).find(|&i| faces()[i].glyph_index(c).is_some());
    let mut part = String::new();
    let mut now = face;
    for c in s.chars() {
        let Some(i) = find(c) else { continue };
        if i != now && !part.is_empty() {
            add(&mut run, &part, now, size);
            part.clear();
        }
        now = i;
        part.push(c);
    }
    if !part.is_empty() {
        add(&mut run, &part, now, size);
    }
    run
}

/// 어느 글꼴에도 없어 영상에서 빠지는 글자들
pub fn missing(s: &str) -> Vec<char> {
    // 보이지 않는 이음 글자와 그림 글자의 꾸밈은 알리지 않음
    let quiet = |c: char| c.is_control() || matches!(c as u32, 0x200B..=0x200F | 0x2060 | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0xFEFF);
    s.chars().filter(|&c| !quiet(c) && faces().iter().all(|f| f.glyph_index(c).is_none())).collect()
}

/// 자리에 들어가지 않으면 뒤를 줄이고 점 셋을 붙임
pub fn fit(s: &str, f: Font, size: f32, room: f32) -> String {
    if width(s, f, size) <= room {
        return s.to_string();
    }
    let v: Vec<char> = s.chars().collect();
    let cut = |n: usize| format!("{}...", v[..n].iter().collect::<String>().trim_end());
    let (mut lo, mut hi) = (0, v.len());
    while lo < hi {
        let m = (lo + hi).div_ceil(2);
        if width(&cut(m), f, size) <= room { lo = m } else { hi = m - 1 }
    }
    cut(lo)
}

fn add(run: &mut Run, s: &str, face: usize, size: f32) {
    let fc = &faces()[face];
    let scale = size / fc.units_per_em() as f32;
    let mut b = UnicodeBuffer::new();
    b.push_str(s);
    let g = rustybuzz::shape(fc, &[], b);
    let mut x = run.width;
    for (i, p) in g.glyph_infos().iter().zip(g.glyph_positions()) {
        run.glyphs.push(Glyph { face, id: i.glyph_id as u16, x: x + p.x_offset as f32 * scale, y: p.y_offset as f32 * scale, scale });
        x += p.x_advance as f32 * scale;
    }
    run.width = x;
}

pub fn width(s: &str, f: Font, size: f32) -> f32 {
    shape(s, f, size).width
}

struct Pen<'a> {
    b: &'a mut PathBuilder,
    x: f32,
    y: f32,
    k: f32,
}
impl ttf_parser::OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.b.move_to(self.x + x * self.k, self.y - y * self.k)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.b.line_to(self.x + x * self.k, self.y - y * self.k)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.b.quad_to(self.x + a * self.k, self.y - b * self.k, self.x + x * self.k, self.y - y * self.k)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let (ox, oy, k) = (self.x, self.y, self.k);
        self.b.cubic_to(ox + a * k, oy - b * k, ox + c * k, oy - d * k, ox + x * k, oy - y * k)
    }
    fn close(&mut self) {
        self.b.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_and_unknown_letters() {
        assert_eq!(fit("짧은 제목", Font::Bold, 20.0, 500.0), "짧은 제목");
        let s = fit(&"아주 긴 제목 ".repeat(20), Font::Bold, 20.0, 200.0);
        assert!(s.ends_with("...") && width(&s, Font::Bold, 20.0) <= 200.0, "{s}");
        assert_eq!(fit("가", Font::Bold, 20.0, 1.0), "...");
        // 한 글꼴에 없는 글자만 다른 글꼴로, 어디에도 없으면 뺌
        assert_eq!(missing("Łódź ツ 한글 ♡\u{FE0F}🎵 ภ"), ['🎵', 'ภ']);
        assert_eq!(width("ツ🎵", Font::Bold, 20.0), width("ツ", Font::Bold, 20.0));
        assert!(width("Łツ", Font::Bold, 20.0) > width("ツ", Font::Bold, 20.0));
    }

    #[test]
    fn pictures_with_wrong_names_and_holes() {
        let d = std::env::temp_dir().join(format!("sampletrace-pic-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // 이름은 jpg 인데 속은 png, 반쯤 비침
        let p = d.join("표지.jpg");
        image::RgbaImage::from_pixel(8, 4, image::Rgba([0, 0, 0, 0])).save_with_format(&p, image::ImageFormat::Png).unwrap();
        assert_eq!(open_image(&p).unwrap().get_pixel(0, 0).0, [255; 4]);
        assert_eq!(Canvas::square(&p, 2).unwrap().px, vec![255; 16]);
        std::fs::write(&p, b"nope").unwrap();
        assert!(open_image(&p).is_none() && open_image(&d.join("없음.png")).is_none());
        let _ = std::fs::remove_dir_all(d);
    }
}

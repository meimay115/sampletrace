//! 시험용 flp 와 zip 만들기 (진짜 FL 이 쓰는 순서를 흉내)

use crate::flp::*;

pub fn u16s(s: &str) -> Vec<u8> {
    let mut v: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    v.extend([0, 0]);
    v
}

fn push(out: &mut Vec<u8>, id: u8, v: &[u8]) {
    out.push(id);
    if id >= 192 {
        let mut n = v.len();
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            out.push(if n > 0 { b | 0x80 } else { b });
            if n == 0 {
                break;
            }
        }
    }
    out.extend_from_slice(v);
}

#[derive(Clone)]
pub struct Ch {
    id: u16,
    path: String,
    pitch: i32,
    rev: bool,
    on: bool,
    name: Option<String>,
}
impl Ch {
    pub fn new(id: u16, path: &str) -> Self {
        Ch { id, path: path.into(), pitch: 0, rev: false, on: true, name: None }
    }
    pub fn pitch(mut self, c: i32) -> Self {
        self.pitch = c;
        self
    }
    pub fn reversed(mut self) -> Self {
        self.rev = true;
        self
    }
    pub fn name(mut self, n: &str) -> Self {
        self.name = Some(n.into());
        self
    }
    pub fn disabled(mut self) -> Self {
        self.on = false;
        self
    }
}

#[derive(Clone, Copy)]
pub struct It {
    pub pos: u32,
    pub index: u16,
    pub len: u32,
    pub flags: u16,
    pub a: f32,
    pub b: f32,
    pub track: u16,
}
const BASE: u16 = 20480;
impl It {
    pub fn clip(ch: u16, pos: u32, len: u32, a: f32, b: f32) -> Self {
        It { pos, index: ch, len, flags: 0x40, a, b, track: 499 }
    }
    pub fn oneshot(ch: u16, pos: u32, len: u32) -> Self {
        Self::clip(ch, pos, len, -0.0, -0.0)
    }
    pub fn pattern(n: u16, pos: u32, len: u32) -> Self {
        Self::clip(BASE + n, pos, len, f32::from_bits(u32::MAX), f32::from_bits(u32::MAX))
    }
    /// 패턴의 from 틱부터 len 만큼
    pub fn pattern_part(n: u16, pos: u32, len: u32, from: u32) -> Self {
        Self::clip(BASE + n, pos, len, f32::from_bits(from), f32::from_bits(from + len))
    }
    pub fn mute(mut self) -> Self {
        self.flags |= 0x2000;
        self
    }
}

#[derive(Clone)]
pub struct FlpBuilder {
    pub version: String,
    pub bpm: f64,
    pub ppq: u16,
    pub ev172: usize,
    pub item_size: usize,
    pub current: Option<u16>,
    pub note_size: usize,
    /// 맨 앞과 채널들 뒤에 끼워 넣을 이벤트
    pub first: Vec<(u8, Vec<u8>)>,
    pub last: Vec<(u8, Vec<u8>)>,
    pats: Vec<(u16, String, Vec<(u32, u32, u16, u16)>)>,
    chs: Vec<Ch>,
    arrs: Vec<(String, Vec<It>)>,
}
impl FlpBuilder {
    pub fn new(version: &str, bpm: f64) -> Self {
        FlpBuilder { version: version.into(), bpm, ppq: 96, ev172: 3, item_size: 88, current: None, note_size: 24, first: vec![], last: vec![], pats: vec![], chs: vec![], arrs: vec![] }
    }
    pub fn channel(&mut self, c: Ch) -> &mut Self {
        self.chs.push(c);
        self
    }
    /// 음은 (자리, 길이, 음 높이, 채널)
    pub fn pattern(&mut self, id: u16, name: &str, notes: &[(u32, u32, u16, u16)]) -> &mut Self {
        self.pats.push((id, name.into(), notes.to_vec()));
        self
    }
    pub fn arrangement(&mut self, name: &str, items: &[It]) -> &mut Self {
        self.arrs.push((name.into(), items.to_vec()));
        self
    }
    pub fn build(&self) -> Vec<u8> {
        let mut d = vec![];
        push(&mut d, EV_FL_VERSION, format!("{}\0", self.version).as_bytes());
        push(&mut d, 159, &5885u32.to_le_bytes());
        push(&mut d, 28, &[1]);
        push(&mut d, EV_172, &[1, 1, 0, 0][..self.ev172]);
        push(&mut d, 192, &u16s("FL Studio"));
        push(&mut d, EV_TEMPO, &((self.bpm * 1000.0).round() as u32).to_le_bytes());
        for (id, v) in &self.first {
            push(&mut d, *id, v);
        }
        push(&mut d, EV_PATTERN_NEW, &1u16.to_le_bytes());
        push(&mut d, EV_NOTES, &[0; 24]);
        for (id, _, notes) in &self.pats {
            push(&mut d, EV_PATTERN_NEW, &id.to_le_bytes());
            let mut p = vec![];
            for n in notes {
                let mut e = vec![0u8; self.note_size];
                e[0..4].copy_from_slice(&n.0.to_le_bytes());
                e[4..6].copy_from_slice(&0x4000u16.to_le_bytes());
                e[6..8].copy_from_slice(&n.3.to_le_bytes());
                e[8..12].copy_from_slice(&n.1.to_le_bytes());
                e[12..14].copy_from_slice(&n.2.to_le_bytes());
                e[16..24].copy_from_slice(&[120, 0, 64, 0, 64, 100, 128, 128]);
                p.extend(e);
            }
            push(&mut d, EV_NOTES, &p);
        }
        // 이름은 음과 떨어져 뒤에 다시 나옴
        for (id, name, _) in self.pats.iter().filter(|p| !p.1.is_empty()) {
            push(&mut d, EV_PATTERN_NEW, &id.to_le_bytes());
            push(&mut d, EV_PATTERN_NAME, &u16s(name));
        }
        for c in &self.chs {
            push(&mut d, EV_CH_NEW, &c.id.to_le_bytes());
            push(&mut d, EV_CH_TYPE, &[4]);
            push(&mut d, 201, &u16s(""));
            push(&mut d, EV_NAME, &u16s(c.name.as_deref().unwrap_or(c.path.rsplit('\\').next().unwrap())));
            push(&mut d, EV_CH_ENABLED, &[c.on as u8]);
            push(&mut d, EV_CH_FX_FLAGS, &(if c.rev { 2u16 } else { 0 }).to_le_bytes());
            let mut p = vec![0u8; 168];
            p[96..100].copy_from_slice(&7u32.to_le_bytes());
            p[100..104].copy_from_slice(&c.pitch.to_le_bytes());
            push(&mut d, EV_CH_PARAMS, &p);
            push(&mut d, EV_SAMPLE_PATH, &u16s(&c.path));
        }
        for (id, v) in &self.last {
            push(&mut d, *id, v);
        }
        for (i, (name, items)) in self.arrs.iter().enumerate() {
            push(&mut d, EV_ARR_NEW, &(i as u16).to_le_bytes());
            push(&mut d, EV_ARR_NAME, &u16s(name));
            let mut p = vec![];
            for it in items {
                let mut e = vec![0u8; self.item_size];
                e[0..4].copy_from_slice(&it.pos.to_le_bytes());
                e[4..6].copy_from_slice(&BASE.to_le_bytes());
                e[6..8].copy_from_slice(&it.index.to_le_bytes());
                e[8..12].copy_from_slice(&it.len.to_le_bytes());
                e[12..14].copy_from_slice(&it.track.to_le_bytes());
                e[18..20].copy_from_slice(&it.flags.to_le_bytes());
                e[24..28].copy_from_slice(&it.a.to_le_bytes());
                e[28..32].copy_from_slice(&it.b.to_le_bytes());
                p.extend(e);
            }
            push(&mut d, EV_PLAYLIST, &p);
            let mut t = [0u8; 66];
            t[12] = 1;
            push(&mut d, EV_TRACK, &t);
        }
        if let Some(c) = self.current {
            push(&mut d, EV_ARR_CURRENT, &c.to_le_bytes());
        }
        // 믹서 쪽에도 172 가 한 번 더 나옴
        push(&mut d, EV_172, &[0, 1, 0, 0][..self.ev172]);
        let mut out = b"FLhd".to_vec();
        out.extend(6u32.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend((self.chs.len() as u16).to_le_bytes());
        out.extend(self.ppq.to_le_bytes());
        out.extend(b"FLdt");
        out.extend((d.len() as u32).to_le_bytes());
        out.extend(d);
        out
    }
}

fn crc32(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for x in b {
        c ^= *x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// 압축하지 않는 zip. 이름을 바이트 그대로 적을 수 있어서 깨진 이름을 흉내 냅니다
pub fn zip_raw(files: &[(&[u8], &[u8])]) -> Vec<u8> {
    let (mut out, mut dir) = (vec![], vec![]);
    for (name, data) in files {
        let at = out.len() as u32;
        let mut h = vec![];
        h.extend([20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0x5D]);
        h.extend(crc32(data).to_le_bytes());
        h.extend((data.len() as u32).to_le_bytes());
        h.extend((data.len() as u32).to_le_bytes());
        h.extend((name.len() as u16).to_le_bytes());
        h.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&h);
        out.extend(*name);
        out.extend(*data);
        dir.extend(b"PK\x01\x02");
        dir.extend([20, 0]);
        dir.extend(&h);
        dir.extend([0; 10]);
        dir.extend(at.to_le_bytes());
        dir.extend(*name);
    }
    let at = out.len() as u32;
    let n = (files.len() as u16).to_le_bytes();
    out.extend(&dir);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend(n);
    out.extend(n);
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0; 2]);
    out
}

/// 16비트 모노 wav
pub fn wav(rate: u32, s: &[f32]) -> Vec<u8> {
    let mut o = b"RIFF".to_vec();
    let n = s.len() as u32 * 2;
    o.extend((36 + n).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(rate.to_le_bytes());
    o.extend((rate * 2).to_le_bytes());
    o.extend(2u16.to_le_bytes());
    o.extend(16u16.to_le_bytes());
    o.extend(b"data");
    o.extend(n.to_le_bytes());
    for x in s {
        o.extend(((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    o
}

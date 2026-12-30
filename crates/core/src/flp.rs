//! flp 읽기 (읽기 전용). 채널, 플레이리스트, 패턴의 음만 읽습니다.
//! 읽는 틀은 FLPBox 의 flp.rs 에서 가져왔고, 채널 설정과 플레이리스트는 새로 짰습니다.
//!
//! 파일 = "FLhd" + u32(6) + i16 형식 + u16 채널 수 + u16 PPQ, 그다음 "FLdt" + u32 길이 + 이벤트들.
//! 이벤트 = 번호 1바이트 + 값. 0~63 은 1바이트, 64~127 은 2바이트, 128~191 은 4바이트,
//! 192~255 는 가변 길이 뒤에 그 길이만큼. 다만 172 는 FL 2026 에서 3바이트입니다.

use crate::Issue;
use serde::Serialize;

pub const EV_CH_ENABLED: u8 = 0;
pub const EV_CH_TYPE: u8 = 21;
pub const EV_CH_NEW: u8 = 64;
pub const EV_METER: u8 = 17;
pub const EV_METER_UNIT: u8 = 18;
pub const EV_MARK_METER: u8 = 33;
pub const EV_MARK_METER_UNIT: u8 = 34;
pub const EV_PATTERN_NEW: u8 = 65;
/// 시간 표시. 0x08000000 이 더해져 있으면 박자표가 바뀌는 곳
pub const EV_MARK: u8 = 148;
pub const EV_CH_FX_FLAGS: u8 = 70;
pub const EV_ARR_NEW: u8 = 99;
pub const EV_ARR_CURRENT: u8 = 100;
pub const EV_TEMPO: u8 = 156;
pub const EV_172: u8 = 172;
pub const EV_PATTERN_NAME: u8 = 193;
pub const EV_SAMPLE_PATH: u8 = 196;
pub const EV_FL_VERSION: u8 = 199;
pub const EV_NAME: u8 = 203;
pub const EV_CH_PARAMS: u8 = 215;
/// 플레이리스트의 구간 선택: 시작과 끝 (틱)
pub const EV_SELECTION: u8 = 217;
/// 패턴에 녹음한 오토메이션: 12바이트씩 (자리, 무엇을, 값)
pub const EV_PATTERN_AUTO: u8 = 223;
pub const EV_NOTES: u8 = 224;
/// 오토메이션 클립이 무엇을 움직이는지: 2 위치에 채널 번호, 8 위치에 무엇을
pub const EV_LINK: u8 = 227;
pub const EV_PLAYLIST: u8 = 233;
pub const EV_TRACK: u8 = 238;
pub const EV_ARR_NAME: u8 = 241;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Channel {
    pub id: u16,
    pub name: String,
    pub kind: Option<u8>,
    pub enabled: bool,
    pub path: Option<String>,
    pub reversed: bool,
    /// 센트
    pub pitch: i32,
}

impl Channel {
    /// 경로의 맨 끝 파일명
    pub fn file_name(&self) -> Option<&str> {
        let p = self.path.as_deref()?;
        p.rsplit(['\\', '/']).next().filter(|s| !s.is_empty())
    }
}

/// 곡의 템포를 가리키는 번호 (FL 의 REC_Tempo)
const REC_TEMPO: u32 = 0x4000_0005;

/// 피아노롤의 음 하나. 스텝 시퀀서로 찍은 것은 길이가 0
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub pos: u32,
    pub len: u32,
    /// 미디 번호 (60 = C5)
    pub key: u16,
    pub channel: u16,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Pattern {
    pub id: u16,
    pub name: String,
    pub notes: Vec<Note>,
    /// 음이 있는데 모양이 달라 읽지 못함
    pub odd: bool,
    /// 템포를 움직이는 오토메이션이 들어 있음
    pub tempo: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub pos: u32,
    pub base: u16,
    pub index: u16,
    pub len: u32,
    /// 아래에서부터 센 트랙 번호 (파일에 적힌 그대로)
    pub track_rev: u16,
    pub flags: u16,
    pub start_ms: f32,
    pub end_ms: f32,
}

impl Item {
    pub fn is_channel(&self) -> bool {
        self.index <= self.base
    }
    pub fn muted(&self) -> bool {
        self.flags & 0x2000 != 0
    }
    /// 패턴 클립이 패턴의 어디서부터 시작하는지 (틱). 패턴은 이 자리를 정수로 쓰고, 통째로면 -1
    pub fn pattern_from(&self) -> u32 {
        let v = self.start_ms.to_bits();
        if v < 1 << 28 { v } else { 0 }
    }
    /// 시작과 끝이 둘 다 -0.0 (FL 2026) 이거나 -1.0 (FL 20) 이면 파일 전체를 한 번
    pub fn is_oneshot(&self) -> bool {
        let whole = |x: f32| x == 0.0 || x == -1.0;
        whole(self.start_ms) && whole(self.end_ms)
    }
    /// 위에서부터 센 트랙 (0부터). FL 20 부터 트랙은 500개
    pub fn track(&self) -> usize {
        499usize.saturating_sub(self.track_rev as usize)
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    pub name: String,
    pub items: Vec<Item>,
    pub item_size: usize,
    /// 트랙이 켜져 있는지 (파일에 적힌 순서)
    pub tracks: Vec<bool>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Flp {
    pub version: String,
    pub ppq: u16,
    pub tempo: f64,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    pub arrangements: Vec<Arrangement>,
    /// 쓰기로 한 배치 (가장 긴 것)
    pub used: usize,
    pub current: Option<usize>,
    /// 저장할 때 플레이리스트에 골라 둔 구간 (틱). FL 은 고른 구간만 뽑음
    pub selection: Option<(u32, u32)>,
    /// 템포를 움직이는 오토메이션 클립의 채널
    pub tempo_auto: Vec<u16>,
    /// 4/4 가 아닌 박자표 (분자, 분모). 곡의 것이 먼저
    pub meters: Vec<(u8, u8)>,
    pub issues: Vec<Issue>,
    /// 172 를 몇 바이트로 읽었는지 (없으면 None)
    pub ev172: Option<usize>,
}

impl Flp {
    pub fn playlist(&self) -> &Arrangement {
        &self.arrangements[self.used]
    }
    pub fn channel(&self, id: u16) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }
    pub fn secs(&self, ticks: f64) -> f64 {
        ticks * 60.0 / self.tempo / self.ppq as f64
    }

    /// 플레이리스트의 `from` 틱이 0 이 되게 옮긴 것. 앞으로 나간 것은 자르고 `end` 틱 뒤에 시작하는 것은 뺌.
    /// `lengths`: 샘플 경로 → 파일 길이 (초)
    pub fn window(&self, from: i64, end: i64, lengths: &std::collections::HashMap<String, f64>) -> Flp {
        let mut f = self.clone();
        let ms = self.secs(1.0) * 1000.0;
        f.arrangements[self.used].items = self
            .playlist()
            .items
            .iter()
            .filter_map(|it| {
                let mut it = *it;
                let pos = it.pos as i64 - from;
                let cut = (-pos).max(0);
                if cut >= it.len as i64 && cut > 0 || pos >= end {
                    return None;
                }
                it.pos = pos.max(0) as u32;
                if cut == 0 {
                    return Some(it);
                }
                if !it.is_channel() {
                    it.start_ms = f32::from_bits(it.pattern_from() + cut as u32);
                } else if it.is_oneshot() {
                    // 파일 전체를 한 번 울리는 것: 잘린 뒤로는 어디부터인지 적어 둠
                    let path = self.channel(it.index).and_then(|c| c.path.as_ref());
                    let whole = path.and_then(|p| lengths.get(p)).map_or(it.len as f64 * ms, |l| l * 1000.0);
                    let (a, b) = (cut as f64 * ms, (it.len as f64 * ms).min(whole));
                    if a >= b {
                        return None;
                    }
                    (it.start_ms, it.end_ms) = (a as f32, b as f32);
                    it.len = ((b / ms).round() as u32).max(cut as u32 + 1);
                } else {
                    it.start_ms += (it.end_ms - it.start_ms) * (cut as f64 / it.len as f64) as f32;
                }
                it.len -= cut as u32;
                Some(it)
            })
            .collect();
        f
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
    end: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Issue> {
        match self.i.checked_add(n) {
            Some(e) if e <= self.end => {
                let s = &self.b[self.i..e];
                self.i = e;
                Ok(s)
            }
            _ => Err(Issue::with("flp_truncated", [self.i.to_string()])),
        }
    }
    fn u8(&mut self) -> Result<u8, Issue> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Issue> {
        Ok(le16(self.take(2)?, 0))
    }
    fn u32(&mut self) -> Result<u32, Issue> {
        Ok(le32(self.take(4)?, 0))
    }
    fn varint(&mut self) -> Result<usize, Issue> {
        let at = self.i;
        let mut v = 0usize;
        for shift in (0..35).step_by(7) {
            let b = self.u8()?;
            v |= ((b & 0x7f) as usize) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(Issue::with("flp_bad_length", [at.to_string()]))
    }
}

fn le16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn utf16(b: &[u8]) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| le16(c, 0)).collect();
    String::from_utf16_lossy(&u).trim_end_matches('\0').trim().to_string()
}
fn ascii(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_end_matches('\0').trim().to_string()
}

fn version_num(v: &str) -> (u32, u32, u32) {
    let mut it = v.split('.').map(|p| p.trim().parse().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// 실제 파일로 값을 맞춰 본 버전과 그 항목 크기.
/// 24.2.2 는 이 코드로, 26.1.1 과 26.2.3 은 앞서 영상을 만든 파이썬 코드로 봤습니다
fn checked_size(v: &str) -> Option<usize> {
    match version_num(v) {
        (24, 2, 2) => Some(60),
        (26, 1, 1) | (26, 2, 3) => Some(88),
        _ => None,
    }
}

struct Tried {
    r: Result<Flp, Issue>,
    saw_172: bool,
    zeros: usize,
}

/// flp 를 읽습니다. 끝이 맞지 않으면 짐작하지 않고 오류를 냅니다.
pub fn parse(b: &[u8]) -> Result<Flp, Issue> {
    let mut four = attempt(b, 4);
    if !four.saw_172 {
        return four.r;
    }
    let mut three = attempt(b, 3);
    if let Ok(f) = &mut four.r {
        f.ev172 = Some(4);
    }
    if let Ok(f) = &mut three.r {
        f.ev172 = Some(3);
    }
    // 어긋나게 읽으면 글자 속 0 바이트가 번호 0 이벤트로 잡혀 크게 늘어납니다
    match (&three.r, &four.r) {
        (Ok(_), Ok(_)) if three.zeros < four.zeros => three.r,
        (Ok(_), Err(_)) => three.r,
        (Err(_), Err(_)) if version_num_of(b).is_some_and(|v| v.0 >= 26) => three.r,
        _ => four.r,
    }
}

/// 둘 다 실패했을 때 어느 쪽 오류를 보여 줄지 고르려고 버전만 먼저 봅니다 (버전은 맨 앞에 있음)
fn version_num_of(b: &[u8]) -> Option<(u32, u32, u32)> {
    let mut r = Reader { b, i: 22, end: b.len() };
    for _ in 0..8 {
        let id = r.u8().ok()?;
        let n = match id {
            0..=63 => 1,
            64..=127 => 2,
            128..=191 => 4,
            _ => r.varint().ok()?,
        };
        let d = r.take(n).ok()?;
        if id == EV_FL_VERSION {
            return Some(version_num(&ascii(d)));
        }
    }
    None
}

fn attempt(b: &[u8], n172: usize) -> Tried {
    let (mut saw_172, mut zeros) = (false, 0);
    let r = read(b, n172, &mut saw_172, &mut zeros);
    Tried { r, saw_172, zeros }
}

fn read(b: &[u8], n172: usize, saw_172: &mut bool, zeros: &mut usize) -> Result<Flp, Issue> {
    let mut r = Reader { b, i: 0, end: b.len() };
    if r.take(4).ok() != Some(b"FLhd") {
        return Err(Issue::new("flp_not_flp"));
    }
    let hlen = r.u32()? as usize;
    if hlen < 6 {
        return Err(Issue::new("flp_not_flp"));
    }
    r.take(4)?;
    let ppq = r.u16()?;
    r.take(hlen - 6)?;
    if r.take(4)? != b"FLdt" || ppq == 0 {
        return Err(Issue::new("flp_not_flp"));
    }
    let dlen = r.u32()? as usize;
    let end = r.i + dlen;
    if end != b.len() {
        return Err(Issue::with("flp_end_mismatch", [end.to_string(), b.len().to_string()]));
    }

    let mut f = Flp { ppq, ..Default::default() };
    let mut unicode = true;
    let mut tempo = None;
    let mut meter = (4u8, 4u8);
    // 박자표가 바뀌는 시간 표시를 읽는 중인지
    let mut mark = None;
    let mut cur: Option<usize> = None;
    let mut pat: Option<usize> = None;
    let mut raw_lists: Vec<(String, Option<&[u8]>, Vec<bool>)> = vec![];
    // FL 20 전에는 99 (새 배치) 없이 233 만 나옵니다
    let mut arr_open = false;

    while r.i < end {
        let id = r.u8()?;
        match id {
            0..=63 => {
                let v = r.u8()?;
                if id == 0 {
                    *zeros += 1;
                }
                match id {
                    EV_METER => meter.0 = v,
                    EV_METER_UNIT => meter.1 = v,
                    EV_MARK_METER => mark = mark.map(|m: (u8, u8)| (v, m.1)),
                    EV_MARK_METER_UNIT => {
                        if let Some(m) = mark.take() {
                            f.meters.push((m.0, v));
                        }
                    }
                    _ => {}
                }
                if let Some(c) = cur {
                    match id {
                        EV_CH_ENABLED => f.channels[c].enabled = v != 0,
                        EV_CH_TYPE => f.channels[c].kind = Some(v),
                        _ => {}
                    }
                }
            }
            EV_172 => {
                *saw_172 = true;
                r.take(n172)?;
            }
            64..=127 => {
                let v = r.u16()?;
                match id {
                    EV_CH_NEW => {
                        pat = None;
                        cur = Some(match f.channels.iter().position(|c| c.id == v) {
                            Some(i) => i,
                            None => {
                                f.channels.push(Channel { id: v, enabled: true, ..Default::default() });
                                f.channels.len() - 1
                            }
                        });
                    }
                    EV_PATTERN_NEW => {
                        cur = None;
                        pat = Some(f.patterns.iter().position(|p| p.id == v).unwrap_or_else(|| {
                            f.patterns.push(Pattern { id: v, ..Default::default() });
                            f.patterns.len() - 1
                        }));
                    }
                    EV_ARR_NEW => {
                        (cur, pat) = (None, None);
                        arr_open = true;
                        raw_lists.push(Default::default());
                    }
                    EV_ARR_CURRENT => f.current = Some(v as usize),
                    EV_CH_FX_FLAGS => {
                        if let Some(c) = cur {
                            f.channels[c].reversed = v & 2 != 0;
                        }
                    }
                    _ => {}
                }
            }
            128..=191 => {
                let v = r.u32()?;
                if id == EV_MARK {
                    mark = (v >= 0x0800_0000).then_some((4, 4));
                }
                if id == EV_TEMPO && (10_000..=1_000_000).contains(&v) {
                    tempo = Some(v as f64 / 1000.0);
                }
            }
            _ => {
                let n = r.varint()?;
                let d = r.take(n)?;
                let text = |d: &[u8]| if unicode { utf16(d) } else { ascii(d) };
                match id {
                    EV_FL_VERSION => {
                        f.version = ascii(d);
                        unicode = version_num(&f.version) >= (11, 5, 0);
                    }
                    EV_SAMPLE_PATH => {
                        if let Some(c) = cur {
                            let p = text(d);
                            f.channels[c].path = (!p.is_empty()).then_some(p);
                        }
                    }
                    EV_PATTERN_NAME => {
                        if let Some(p) = pat {
                            f.patterns[p].name = text(d);
                        }
                    }
                    EV_NOTES => {
                        if let Some(p) = pat {
                            match notes(d) {
                                Some(n) => f.patterns[p].notes = n,
                                None => f.patterns[p].odd = true,
                            }
                        }
                    }
                    EV_PATTERN_AUTO => {
                        if let Some(p) = pat {
                            f.patterns[p].tempo |= d.len() % 12 == 0 && d.chunks_exact(12).any(|c| le32(c, 4) == REC_TEMPO);
                        }
                    }
                    EV_LINK if d.len() >= 12 && le32(d, 8) == REC_TEMPO => f.tempo_auto.push(le16(d, 2)),
                    EV_SELECTION if d.len() >= 8 => f.selection = Some((le32(d, 0), le32(d, 4))).filter(|s| s.0 < s.1 && s.1 < 1 << 28),
                    EV_NAME => {
                        if let Some(c) = cur {
                            f.channels[c].name = text(d);
                        }
                    }
                    EV_CH_PARAMS if d.len() >= 104 => {
                        if let Some(c) = cur {
                            // 96 위치의 int64 를 오른쪽으로 32비트 민 값
                            f.channels[c].pitch = (i64::from_le_bytes(d[96..104].try_into().unwrap()) >> 32) as i32;
                        }
                    }
                    EV_PLAYLIST => {
                        cur = None;
                        match raw_lists.last_mut() {
                            Some(l) if arr_open && l.1.is_none() => l.1 = Some(d),
                            _ => raw_lists.push((String::new(), Some(d), vec![])),
                        }
                    }
                    EV_ARR_NAME => {
                        if let Some(l) = raw_lists.last_mut() {
                            l.0 = text(d);
                        }
                    }
                    EV_TRACK if d.len() > 12 => {
                        if let Some(l) = raw_lists.last_mut() {
                            l.2.push(d[12] != 0);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    f.meters.insert(0, meter);
    f.meters.retain(|m| *m != (4, 4) && m.0 > 0 && m.1 > 0);
    f.meters.dedup();
    f.tempo = tempo.ok_or(Issue::new("flp_no_tempo"))?;
    let mut best = 0;
    for (name, raw, tracks) in raw_lists {
        let raw = raw.unwrap_or(&[]);
        let (item_size, items) = playlist_items(raw)?;
        f.arrangements.push(Arrangement { name, items, item_size, tracks });
        if raw.len() > best {
            best = raw.len();
            f.used = f.arrangements.len() - 1;
        }
    }
    if best == 0 {
        return Err(Issue::new("flp_no_playlist"));
    }

    let size = f.playlist().item_size;
    match checked_size(&f.version) {
        None => f.issues.push(Issue::with("flp_unchecked_version", [f.version.clone()])),
        Some(want) if want != size => f.issues.push(Issue::with("flp_item_size", [size.to_string(), want.to_string()])),
        _ => {}
    }
    if f.arrangements.len() > 1 {
        let i = f.used;
        f.issues.push(Issue::with(
            "flp_many_playlists",
            [f.arrangements.len().to_string(), (i + 1).to_string(), f.arrangements[i].name.clone()],
        ));
        if let Some(c) = f.current.filter(|c| *c != i && *c < f.arrangements.len()) {
            f.issues.push(Issue::with("flp_other_current", [(c + 1).to_string(), (i + 1).to_string()]));
        }
    }
    Ok(f)
}

/// 항목 크기는 FL 20 이 32, FL 21 이 60, FL 2026 이 88바이트. 나머지는 모양을 보고 고릅니다:
/// 모든 항목의 4바이트 위치(패턴 기준 번호)가 같고 0 이 아니어야 합니다.
fn playlist_items(d: &[u8]) -> Result<(usize, Vec<Item>), Issue> {
    if d.is_empty() {
        return Ok((88, vec![]));
    }
    let base = if d.len() >= 32 { le16(d, 4) } else { 0 };
    let fits = |s: usize| {
        d.len() % s == 0 && base != 0 && d.chunks_exact(s).all(|c| le16(c, 4) == base && f32_ok(c, 24) && f32_ok(c, 28))
    };
    let known = [88usize, 60, 32];
    let size = known
        .into_iter()
        .chain((32..=256).step_by(4).filter(|s| !known.contains(s)))
        .find(|s| fits(*s))
        .ok_or(Issue::with("flp_playlist_shape", [d.len().to_string()]))?;
    let items = d
        .chunks_exact(size)
        .map(|c| Item {
            pos: le32(c, 0),
            base: le16(c, 4),
            index: le16(c, 6),
            len: le32(c, 8),
            track_rev: le16(c, 12),
            flags: le16(c, 18),
            start_ms: f32::from_bits(le32(c, 24)),
            end_ms: f32::from_bits(le32(c, 28)),
        })
        .collect();
    Ok((size, items))
}

/// 음 하나는 FL 20 과 24 에서 24바이트: 자리 u32, 표시 u16, 채널 u16, 길이 u32, 음 높이 u16, ...
/// 뒤에 값이 더 붙은 버전이 나와도 앞쪽은 같다고 보고, 자리 순서와 음 높이가 맞는 크기를 찾습니다
fn notes(d: &[u8]) -> Option<Vec<Note>> {
    let fits = |s: usize| {
        d.len() % s == 0
            && d.chunks_exact(s).all(|c| le16(c, 12) <= 131)
            && (s == 24 || d.chunks_exact(s).zip(d.chunks_exact(s).skip(1)).all(|(a, b)| le32(a, 0) <= le32(b, 0)))
    };
    let s = (24..=96).step_by(4).find(|s| fits(*s))?;
    Some(d.chunks_exact(s).map(|c| Note { pos: le32(c, 0), channel: le16(c, 6), len: le32(c, 8), key: le16(c, 12) }).collect())
}

fn f32_ok(c: &[u8], i: usize) -> bool {
    // 패턴 항목은 이 자리를 정수로 쓰므로(-1 이면 NaN) 채널 항목만 봅니다
    le16(c, 6) > le16(c, 4) || f32::from_bits(le32(c, i)).is_finite()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn tempo_automation_and_meters() {
        let mut b = FlpBuilder::new("24.2.2.1", 120.0);
        b.channel(Ch::new(0, "C:\\s\\a.wav")).channel(Ch::new(1, ""));
        b.first = vec![(EV_METER, vec![3]), (EV_METER_UNIT, vec![4]), (EV_MARK, 0x0800_0180u32.to_le_bytes().to_vec()), (EV_MARK_METER, vec![7]), (EV_MARK_METER_UNIT, vec![8]),
            // 그냥 시간 표시는 박자표가 아님
            (EV_MARK, 96u32.to_le_bytes().to_vec()), (EV_MARK_METER, vec![5]), (EV_MARK_METER_UNIT, vec![4])];
        let link = |ch: u16, what: u32| [&[0, 0][..], &ch.to_le_bytes(), &[0; 4], &what.to_le_bytes(), &[0; 8]].concat();
        b.last = vec![(EV_LINK, link(0, 0x2240_1f01)), (EV_LINK, link(1, REC_TEMPO))];
        b.arrangement("", &[It::clip(0, 0, 384, 0.0, 1000.0), It::clip(1, 768, 96, 0.0, 1.0)]);
        let f = parse(&b.build()).unwrap();
        assert_eq!((&f.tempo_auto[..], &f.meters[..]), (&[1u16][..], &[(3, 4), (7, 8)][..]));
        let a = crate::analyze::analyze(&f, &Default::default());
        let codes: Vec<&str> = a.issues.iter().map(|i| i.code).collect();
        assert!(codes.contains(&"tempo_moves") && codes.contains(&"meter"), "{codes:?}");
        assert_eq!(a.issues.iter().find(|i| i.code == "tempo_moves").unwrap().args, ["0:04"]);
        let quiet = parse(&FlpBuilder::new("24.2.2.1", 120.0).arrangement("", &[It::clip(0, 0, 384, 0.0, 1000.0)]).build()).unwrap();
        assert!(quiet.tempo_auto.is_empty() && quiet.meters.is_empty());
    }

    fn song() -> FlpBuilder {
        let mut b = FlpBuilder::new("26.2.3.6000", 205.0);
        b.channel(Ch::new(0, "C:\\s\\stay.wav").pitch(400));
        b.channel(Ch::new(1, "C:\\s\\ピアノ.wav").pitch(-400).reversed());
        b.channel(Ch::new(2, "C:\\s\\off.wav").disabled());
        b.arrangement("Arrangement", &[
            It::clip(0, 0, 96 * 4, 1000.0, 3000.0),
            It::clip(1, 960, 96 * 32, 500.0, 9500.0).mute(),
            It::pattern(3, 0, 384),
            It::oneshot(2, 384, 96),
        ]);
        b
    }

    #[test]
    fn reads_channels_and_playlist() {
        let f = parse(&song().build()).unwrap();
        assert_eq!((f.tempo, f.ppq, f.version.as_str()), (205.0, 96, "26.2.3.6000"));
        assert_eq!(f.ev172, Some(3));
        let c = &f.channels;
        assert_eq!(c.iter().map(|c| (c.pitch, c.reversed, c.enabled)).collect::<Vec<_>>(),
            vec![(400, false, true), (-400, true, true), (0, false, false)]);
        assert_eq!(c[1].file_name(), Some("ピアノ.wav"));
        let p = f.playlist();
        assert_eq!(p.items.len(), 4);
        assert!(p.items[0].is_channel() && !p.items[2].is_channel());
        assert!(p.items[1].muted() && !p.items[0].muted());
        assert!(p.items[3].is_oneshot());
        assert_eq!((p.items[0].start_ms, p.items[0].end_ms), (1000.0, 3000.0));
        assert!(f.issues.is_empty(), "{:?}", f.issues);
    }

    #[test]
    fn reads_piano_roll() {
        for size in [24, 32] {
            let mut b = song();
            b.note_size = size;
            b.pattern(3, "리드", &[(0, 96, 60, 0), (96, 48, 72, 0), (96, 48, 64, 1)]).pattern(4, "", &[(24, 0, 60, 2)]);
            let f = parse(&b.build()).unwrap();
            let p = f.patterns.iter().find(|p| p.id == 3).unwrap();
            assert_eq!((p.name.as_str(), p.odd), ("리드", false));
            assert_eq!(p.notes.iter().map(|n| (n.pos, n.len, n.key, n.channel)).collect::<Vec<_>>(), [(0, 96, 60, 0), (96, 48, 72, 0), (96, 48, 64, 1)]);
            assert_eq!(f.patterns.iter().find(|p| p.id == 4).unwrap().notes.len(), 1);
            assert_eq!(f.channels.len(), 3);
        }
        assert_eq!(notes(&[0xff; 24]), None);
        assert_eq!(It::pattern(3, 0, 96).a.to_bits(), u32::MAX);
        let mut b = song();
        b.arrangement("x", &[It::pattern(1, 0, 96), It::pattern_part(1, 96, 96, 240)].repeat(5));
        let f = parse(&b.build()).unwrap();
        assert_eq!(f.playlist().items[..2].iter().map(|i| i.pattern_from()).collect::<Vec<_>>(), [0, 240]);
    }

    #[test]
    fn window_moves_and_cuts() {
        let mut b = FlpBuilder::new("24.2.2.1", 120.0);
        b.channel(Ch::new(0, "a.wav")).channel(Ch::new(1, "b.wav"));
        b.pattern(1, "", &[(0, 96, 60, 0)]);
        b.arrangement("", &[
            It::clip(0, 0, 96 * 8, 1000.0, 5000.0),
            It::clip(0, 96 * 8, 96 * 4, 0.0, 2000.0),
            It::pattern_part(1, 96 * 2, 96 * 4, 48),
            It::pattern(1, 96 * 3, 96 * 4),
            It::oneshot(1, 96 * 2, 96 * 8),
            It::oneshot(1, 96, 96 * 8),
            It::clip(0, 0, 96 * 4, 0.0, 2000.0),
            It::clip(0, 96 * 20, 96, 0.0, 500.0),
        ]);
        let f = parse(&b.build()).unwrap();
        // 원샷은 1.3초짜리. 4박 앞을 자르면 하나는 0.3초 남고 하나는 이미 끝남
        let w = f.window(96 * 4, 96 * 16, &[("b.wav".to_string(), 1.3)].into());
        let v: Vec<_> = w.playlist().items.iter().map(|i| (i.pos, i.len)).collect();
        assert_eq!(v, [(0, 96 * 4), (96 * 4, 96 * 4), (0, 96 * 2), (0, 96 * 3), (0, 58)]);
        let i = &w.playlist().items;
        assert_eq!((i[0].start_ms, i[0].end_ms), (3000.0, 5000.0));
        assert_eq!((i[2].pattern_from(), i[3].pattern_from()), (48 + 96 * 2, 96));
        assert_eq!((i[4].start_ms, i[4].end_ms), (1000.0, 1300.0));
        // 앞에 빈 곳이 붙은 곡
        assert_eq!(f.window(-96, 96 * 90, &Default::default()).playlist().items[0].pos, 96);
        assert_eq!(format!("{:?}", f.window(0, 96 * 90, &Default::default())), format!("{f:?}"));
    }

    #[test]
    fn older_files_with_four_byte_172() {
        let mut b = song();
        b.ev172 = 4;
        let f = parse(&b.build()).unwrap();
        assert_eq!(f.ev172, Some(4));
        assert_eq!(f.channels.len(), 3);
        assert_eq!(f.playlist().items.len(), 4);
    }

    #[test]
    fn item_sizes() {
        for (size, ver) in [(32, "20.8.4.2576"), (60, "21.0.3.3517"), (88, "26.1.1.5000"), (92, "27.0.0.1")] {
            let mut b = song();
            b.version = ver.into();
            b.item_size = size;
            let f = parse(&b.build()).unwrap();
            assert_eq!(f.playlist().item_size, size);
            assert_eq!(f.playlist().items[1].end_ms, 9500.0);
            assert_eq!(f.issues.iter().any(|i| i.code == "flp_unchecked_version"), size != 88);
        }
    }

    #[test]
    fn picks_longest_arrangement() {
        let mut b = song();
        b.arrangement("긴 것", &vec![It::clip(0, 0, 96, 0.0, 292.0); 9]);
        b.arrangement("빈 것", &[]);
        b.current = Some(0);
        let f = parse(&b.build()).unwrap();
        assert_eq!((f.used, f.arrangements.len()), (1, 3));
        let codes: Vec<_> = f.issues.iter().map(|i| i.code).collect();
        assert_eq!(codes, ["flp_many_playlists", "flp_other_current"]);
    }

    #[test]
    fn wrong_end_is_an_error() {
        let mut b = song().build();
        b.push(0);
        assert_eq!(parse(&b).unwrap_err().code, "flp_end_mismatch");
        let b = song().build();
        for n in 0..b.len() {
            assert!(parse(&b[..n]).is_err(), "{n}");
        }
    }

    #[test]
    fn garbage_does_not_panic() {
        let good = song().build();
        let mut seed = 1u32;
        for _ in 0..4000 {
            let mut b = good.clone();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let i = 22 + (seed >> 8) as usize % (b.len() - 22);
                b[i] = (seed >> 24) as u8;
            }
            let _ = parse(&b);
        }
    }

    /// 진짜 flp 가 있을 때만: SAMPLETRACE_REAL_FLP=경로
    #[test]
    fn real_file_if_given() {
        let Ok(p) = std::env::var("SAMPLETRACE_REAL_FLP") else { return };
        let f = parse(&std::fs::read(p).unwrap()).unwrap();
        if f.version == "20.8.4.2576" {
            // PyFLP 의 시험 파일: 값은 그쪽 시험과 맞춰 둠
            assert_eq!((f.tempo, f.playlist().items.len(), f.playlist().item_size), (69.42, 22, 32));
            assert!(f.playlist().items.iter().filter(|i| i.is_channel()).all(|i| i.is_oneshot()));
            assert_eq!(f.playlist().tracks.iter().position(|t| !t), Some(2)); // "Disabled" 트랙
        }
        println!("{} {} BPM 채널 {} 항목 {} 172={:?}", f.version, f.tempo, f.channels.len(), f.playlist().items.len(), f.ev172);
    }
}

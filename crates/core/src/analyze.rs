//! 샘플 목록과 클립 목록 만들기.

use crate::audio::Sound;
use crate::flp::Flp;
use crate::Issue;
use serde::Serialize;
use std::collections::HashMap;

/// 곡에서 한 번 울리는 조각. 시간은 모두 초, 원본 위치는 늘 원래 방향 기준입니다
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Clip {
    pub t0: f64,
    pub t1: f64,
    pub s0: f64,
    pub s1: f64,
    /// 원본에서 쓰인 길이 ÷ 곡에서 흐른 길이. 원샷은 알 수 없음
    pub ratio: Option<f64>,
    /// 플레이리스트 트랙 (아래에서부터 센 번호 그대로)
    pub track: u16,
    /// 합치기 전 클립 수
    pub joined: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Tempo {
    pub ratio: f64,
    /// 원래 BPM. 250 을 넘으면 곡 BPM 과 함께 반으로
    pub orig: f64,
    pub song: f64,
    pub first: f64,
    /// 이 빠르기로 울린 시간 (초)
    pub secs: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Sample {
    pub path: String,
    pub file: String,
    pub channels: Vec<u16>,
    /// 가장 오래 쓰인 피치 (센트)
    pub pitch: i32,
    /// 쓰인 피치가 여럿일 때 모두, 오래 쓰인 순서
    pub pitches: Vec<i32>,
    pub reversed: bool,
    /// 원본 길이 (초). 파일이 없으면 None
    pub length: Option<f64>,
    pub tempos: Vec<Tempo>,
    pub first: f64,
    pub secs: f64,
    pub clips: Vec<Clip>,
    /// 음소거된 클립 수 (clips 에는 없음)
    pub muted: usize,
}

/// 곡에서 울리는 음 하나 (초)
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct NoteBar {
    pub t0: f64,
    pub t1: f64,
    pub key: u16,
}

/// 플레이리스트에 놓인 피아노롤 패턴
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PatternUse {
    pub id: u16,
    pub name: String,
    /// 이 패턴이 울리는 채널 이름
    pub channels: Vec<String>,
    pub notes: Vec<NoteBar>,
    /// 음이 이어지는 구간. 한 마디 안쪽의 쉼은 이어진 것으로 봄
    pub spans: Vec<(f64, f64)>,
    pub first: f64,
    pub secs: f64,
    /// 플레이리스트에 놓인 횟수
    pub placed: usize,
    pub muted: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Analysis {
    pub version: String,
    pub bpm: f64,
    pub ppq: u16,
    /// 완성곡이 박 중간에서 시작하면, 첫 박까지 남은 박 (0~1)
    pub phase: f64,
    pub beats: f64,
    pub secs: f64,
    /// 많이 쓰인 순서
    pub samples: Vec<Sample>,
    /// 한 곡을 나눈 파일로 보이는 짝 (`samples` 의 번호)
    pub stems: Vec<(usize, usize)>,
    /// 처음 나오는 순서
    pub patterns: Vec<PatternUse>,
    /// 꺼진 채널이라 뺀 샘플
    pub off: Vec<String>,
    pub issues: Vec<Issue>,
}

/// 65.2 → 1:05
pub fn mmss(t: f64) -> String {
    format!("{}:{:02}", t as u32 / 60, t as u32 % 60)
}

/// 원래 BPM 과 곡 BPM. 250 을 넘으면 둘 다 반
pub fn tempo_pair(song_bpm: f64, ratio: f64) -> (f64, f64) {
    let orig = song_bpm / ratio;
    if orig > 250.0 {
        (orig / 2.0, song_bpm / 2.0)
    } else {
        (orig, song_bpm)
    }
}

/// `lengths`: 샘플 경로 → 파일 길이(초). 없어도 되지만 원샷과 역재생에는 필요합니다
pub fn analyze(flp: &Flp, lengths: &HashMap<String, f64>) -> Analysis {
    let mut issues = flp.issues.clone();
    let pl = flp.playlist();
    let tick = flp.secs(1.0);
    // 역재생이면 파일이 같아도 다른 줄. 피치만 다른 것은 한 줄에서 숫자가 바뀜
    let mut order: Vec<(String, bool)> = vec![];
    let mut map: HashMap<(String, bool), Sample> = HashMap::new();
    let mut by_pitch: HashMap<(String, bool), Vec<(i32, f64)>> = HashMap::new();
    let (mut off, mut odd) = (vec![], 0);
    let (mut end, mut track_off) = (0u64, 0);

    for it in &pl.items {
        // 음소거된 클립도 곡 길이에는 들어감 (FL 이 렌더하는 길이와 같음)
        end = end.max(it.pos as u64 + it.len as u64);
        if !it.is_channel() {
            continue;
        }
        let Some(ch) = flp.channel(it.index) else { continue };
        // 자동화 클립은 샘플 경로가 없음
        let (Some(path), Some(file)) = (&ch.path, ch.file_name()) else { continue };
        if !ch.enabled {
            if !off.contains(&file.to_string()) {
                off.push(file.to_string());
            }
            continue;
        }
        let k = (path.clone(), ch.reversed);
        let length = lengths.get(path).copied();
        let s = map.entry(k.clone()).or_insert_with(|| {
            order.push(k.clone());
            Sample {
                path: path.clone(),
                file: file.to_string(),
                channels: vec![],
                pitch: ch.pitch,
                pitches: vec![],
                reversed: ch.reversed,
                length,
                tempos: vec![],
                first: 0.0,
                secs: 0.0,
                clips: vec![],
                muted: 0,
            }
        });
        if !s.channels.contains(&ch.id) {
            s.channels.push(ch.id);
        }
        if it.muted() {
            s.muted += 1;
            continue;
        }
        // 꺼진 트랙은 알리기만 하고 빼지 않음 (진짜 FL 2026 파일로 아직 맞춰 보지 못함)
        track_off += pl.tracks.get(it.track()).is_some_and(|on| !on) as usize;
        let (t0, mut t1) = (it.pos as f64 * tick, (it.pos as f64 + it.len as f64) * tick);
        let (a, b, ratio) = if it.is_oneshot() {
            // 파일이 클립보다 짧으면 파일이 끝나는 데까지만 울림. 늘린 비율은 적혀 있지 않아 1 로 봄
            let n = length.unwrap_or(t1 - t0).min(t1 - t0);
            t1 = t0 + n;
            (0.0, n, None)
        } else {
            let (a, b) = (it.start_ms as f64 / 1000.0, it.end_ms as f64 / 1000.0);
            (a, b, Some((b - a) / (t1 - t0)))
        };
        if !(t1 > t0 && b > a && a > -0.001 && ratio.is_none_or(|r| (0.05..20.0).contains(&r))) {
            odd += 1;
            continue;
        }
        // 역재생은 뒤집힌 소리 기준으로 적혀 있음
        let (s0, s1) = match (ch.reversed, length) {
            (true, Some(l)) => ((l - b).max(0.0), l - a),
            _ => (a, b),
        };
        let v = by_pitch.entry(k).or_default();
        match v.iter_mut().find(|x| x.0 == ch.pitch) {
            Some(x) => x.1 += t1 - t0,
            None => v.push((ch.pitch, t1 - t0)),
        }
        s.clips.push(Clip { t0, t1, s0, s1, ratio, track: it.track_rev, joined: 1 });
    }

    let mut samples = vec![];
    for k in order {
        let mut s = map.remove(&k).unwrap();
        if let Some(mut v) = by_pitch.remove(&k) {
            v.sort_by(|a, b| b.1.total_cmp(&a.1));
            s.pitches = v.iter().map(|x| x.0).collect();
            s.pitch = s.pitches[0];
        }
        if s.reversed && s.length.is_none() {
            issues.push(Issue::with("sample_length_needed", [s.file.clone()]));
        }
        s.clips = join(std::mem::take(&mut s.clips), s.reversed && s.length.is_some(), tick);
        summarize(&mut s, flp.tempo);
        samples.push(s);
    }
    samples.sort_by(|a, b| b.secs.total_cmp(&a.secs).then(a.first.total_cmp(&b.first)));
    if odd > 0 {
        issues.push(Issue::with("clip_odd", [odd.to_string()]));
    }
    if track_off > 0 {
        issues.push(Issue::with("track_off", [track_off.to_string()]));
    }
    // 템포가 움직이는 곡은 처음 템포로만 셈하므로 바뀐 뒤가 어긋남
    let moving = |i: &&crate::flp::Item| !i.muted() && if i.is_channel() { flp.tempo_auto.contains(&i.index) } else { flp.patterns.iter().any(|p| p.tempo && p.id == i.index - i.base) };
    if let Some(at) = pl.items.iter().filter(moving).map(|i| i.pos).min() {
        issues.push(Issue::with("tempo_moves", [mmss(at as f64 * tick)]));
    }
    if let Some(m) = flp.meters.first() {
        issues.push(Issue::with("meter", [format!("{}/{}", m.0, m.1)]));
    }
    let stems = stems(&samples);
    let (patterns, with_samples, unread) = patterns(flp);
    if with_samples > 0 {
        issues.push(Issue::with("pattern_items", [with_samples.to_string()]));
    }
    if unread > 0 {
        issues.push(Issue::with("pattern_notes", [unread.to_string()]));
    }
    Analysis {
        version: flp.version.clone(),
        bpm: flp.tempo,
        ppq: flp.ppq,
        phase: 0.0,
        beats: end as f64 / flp.ppq as f64,
        secs: end as f64 * tick,
        samples,
        stems,
        patterns,
        off,
        issues,
    }
}

/// 같은 폴더의 두 파일이 곡의 같은 때에 원본의 같은 자리를 울린 적이 있으면 한 곡을 나눈 것으로 봄.
/// 둘 다 맨 처음부터 울린 것은 킥과 스네어처럼 우연일 수 있어 세지 않음
fn stems(samples: &[Sample]) -> Vec<(usize, usize)> {
    let folder = |s: &Sample| s.path.len() - s.path.rsplit(['\\', '/']).next().map_or(0, str::len);
    let mut out = vec![];
    for (i, x) in samples.iter().enumerate() {
        for (j, y) in samples.iter().enumerate().skip(i + 1) {
            let same = x.reversed == y.reversed && x.path[..folder(x)] == y.path[..folder(y)];
            if same && x.clips.iter().any(|c| c.ratio.is_some() && y.clips.iter().any(|d| in_step(c, d, x.reversed))) {
                out.push((i, j));
            }
        }
    }
    out
}

fn in_step(c: &Clip, d: &Clip, reversed: bool) -> bool {
    let (Some(r), Some(q)) = (c.ratio, d.ratio) else { return false };
    let (a, b) = (c.t0.max(d.t0), c.t1.min(d.t1));
    let at = |c: &Clip, r: f64, t: f64| if reversed { c.s1 - (t - c.t0) * r } else { c.s0 + (t - c.t0) * r };
    let (x, y) = (at(c, r, a), at(d, q, a));
    b - a > 0.2 && (r / q - 1.0).abs() < 0.02 && (x - y).abs() < 0.03 && (c.s0 > 0.05 || d.s0 > 0.05)
}

/// 플레이리스트의 패턴들: (음이 있는 것, 샘플을 친 패턴 수, 읽지 못한 패턴 수)
fn patterns(flp: &Flp) -> (Vec<PatternUse>, usize, usize) {
    let tick = flp.secs(1.0);
    let (mut out, mut with_samples, mut unread) = (vec![], 0, 0);
    for p in &flp.patterns {
        let items: Vec<_> = flp.playlist().items.iter().filter(|i| !i.is_channel() && i.index - i.base == p.id).collect();
        if items.is_empty() {
            continue;
        }
        unread += p.odd as usize;
        // 꺼진 채널의 음은 들리지 않음
        let on: Vec<_> = p.notes.iter().filter(|n| flp.channel(n.channel).is_none_or(|c| c.enabled)).collect();
        let mut channels: Vec<String> = vec![];
        let mut sampled = false;
        for c in on.iter().filter_map(|n| flp.channel(n.channel)) {
            let name = if c.name.is_empty() { c.file_name().unwrap_or("").to_string() } else { c.name.trim().to_string() };
            if !name.is_empty() && !channels.contains(&name) {
                channels.push(name);
            }
            sampled |= c.path.is_some();
        }
        with_samples += sampled as usize;
        let (mut notes, mut muted): (Vec<NoteBar>, usize) = (vec![], 0);
        for it in &items {
            if it.muted() {
                muted += 1;
                continue;
            }
            let (from, end) = (it.pattern_from() as i64, it.len as i64);
            for n in &on {
                // 스텝 시퀀서의 음은 길이가 없어 한 스텝으로
                let len = if n.len == 0 { (flp.ppq as i64 / 4).max(1) } else { n.len as i64 };
                let (a, b) = ((n.pos as i64 - from).max(0), (n.pos as i64 - from + len).min(end));
                if b > a {
                    let at = |x: i64| (it.pos as i64 + x) as f64 * tick;
                    notes.push(NoteBar { t0: at(a), t1: at(b), key: n.key });
                }
            }
        }
        if notes.is_empty() {
            continue;
        }
        notes.sort_by(|a, b| a.t0.total_cmp(&b.t0).then(a.key.cmp(&b.key)).then(b.t1.total_cmp(&a.t1)));
        // 악기를 겹쳐 같은 음을 여러 채널로 친 것은 하나로
        notes.dedup_by(|b, a| a.key == b.key && (a.t0 - b.t0).abs() < 1e-9);
        let mut spans: Vec<(f64, f64)> = vec![];
        for n in &notes {
            match spans.last_mut() {
                Some(l) if n.t0 - l.1 <= flp.secs(flp.ppq as f64 * 4.0) + 1e-6 => l.1 = l.1.max(n.t1),
                _ => spans.push((n.t0, n.t1)),
            }
        }
        out.push(PatternUse {
            id: p.id,
            name: if p.name.is_empty() { format!("Pattern {}", p.id) } else { p.name.clone() },
            channels,
            first: notes[0].t0,
            secs: spans.iter().map(|s| s.1 - s.0).sum(),
            placed: items.len() - muted,
            muted,
            notes,
            spans,
        });
    }
    out.sort_by(|a, b| a.first.total_cmp(&b.first));
    (out, with_samples, unread)
}

impl Analysis {
    /// 완성곡 길이와 견줌. 0.5초 넘게 다르면 알림
    pub fn check_length(&mut self, song_secs: f64) {
        if (song_secs - self.secs).abs() > 0.5 {
            self.issues.push(Issue::with("length_mismatch", [format!("{:.1}", self.secs), format!("{song_secs:.1}")]));
        }
    }
}

/// 원본에서도 곡에서도 바로 이어지는 클립을 하나로 합칩니다
fn join(mut v: Vec<Clip>, backwards: bool, tick: f64) -> Vec<Clip> {
    v.sort_by(|a, b| a.t0.total_cmp(&b.t0).then(a.track.cmp(&b.track)));
    let mut out: Vec<Clip> = vec![];
    for c in v {
        let hit = out.iter_mut().rev().take(64).find(|p| {
            let same = match (p.ratio, c.ratio) {
                (Some(x), Some(y)) => (x / y - 1.0).abs() < 0.02 || c.t1 - c.t0 < 0.25 || p.t1 - p.t0 < 0.25,
                _ => false, // 원샷은 늘 처음부터 다시 울림
            };
            // 플레이리스트 위치는 틱에 맞춰지므로 원본 쪽은 한 틱쯤 어긋날 수 있음
            let gap = if backwards { p.s0 - c.s1 } else { c.s0 - p.s1 };
            same && (c.t0 - p.t1).abs() < tick * 1.5 && gap.abs() < 0.01
        });
        match hit {
            Some(p) => {
                p.t1 = c.t1;
                if backwards {
                    p.s0 = c.s0
                } else {
                    p.s1 = c.s1
                }
                p.ratio = Some((p.s1 - p.s0) / (p.t1 - p.t0));
                p.joined += c.joined;
            }
            None => out.push(c),
        }
    }
    out
}

fn summarize(s: &mut Sample, bpm: f64) {
    s.first = s.clips.iter().map(|c| c.t0).fold(f64::INFINITY, f64::min);
    if s.clips.is_empty() {
        s.first = 0.0;
    }
    s.secs = covered(&s.clips);
    // 짧은 조각은 틱 하나에도 비율이 크게 흔들리므로 긴 것부터 묶음
    let mut by_len: Vec<&Clip> = s.clips.iter().filter(|c| c.ratio.is_some()).collect();
    by_len.sort_by(|a, b| (b.t1 - b.t0).total_cmp(&(a.t1 - a.t0)));
    s.tempos.clear();
    for c in by_len {
        let (r, d) = (c.ratio.unwrap(), c.t1 - c.t0);
        // 틱 반 개씩의 오차에 여유를 더함
        let slack = 0.006 + 0.004 / d;
        match s.tempos.iter_mut().find(|t| (t.ratio / r - 1.0).abs() < slack) {
            Some(t) => {
                t.secs += d;
                t.first = t.first.min(c.t0);
            }
            None => {
                let (orig, song) = tempo_pair(bpm, r);
                s.tempos.push(Tempo { ratio: r, orig, song, first: c.t0, secs: d });
            }
        }
    }
    s.tempos.sort_by(|a, b| b.secs.total_cmp(&a.secs));
}

/// 겹친 부분을 한 번만 센 길이
fn covered(v: &[Clip]) -> f64 {
    let mut iv: Vec<(f64, f64)> = v.iter().map(|c| (c.t0, c.t1)).collect();
    iv.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut sum, mut end) = (0.0, f64::NEG_INFINITY);
    for (a, b) in iv {
        if b > end {
            sum += b - a.max(end);
            end = b;
        }
    }
    sum
}

/// 긴 클립의 앞뒤 무음을 잘라 냅니다. 통째로 무음이면 뺍니다
pub fn trim_silence(s: &mut Sample, sound: &Sound, bpm: f64) {
    const LONG: f64 = 1.0;
    let rev = s.reversed;
    s.clips.retain_mut(|c| {
        if c.t1 - c.t0 < LONG {
            return true;
        }
        let Some((a, b)) = sound.audible(c.s0, c.s1, 50.0, -60.0) else { return false };
        let r = (c.s1 - c.s0) / (c.t1 - c.t0);
        let (head, tail) = ((a - c.s0) / r, (c.s1 - b) / r);
        let (head, tail) = if rev { (tail, head) } else { (head, tail) };
        c.t0 += head;
        c.t1 -= tail;
        (c.s0, c.s1) = (a, b);
        true
    });
    summarize(s, bpm);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flp;
    use crate::testkit::*;

    fn run(b: &FlpBuilder, len: &[(&str, f64)]) -> Analysis {
        let f = flp::parse(&b.build()).unwrap();
        analyze(&f, &len.iter().map(|(p, l)| (p.to_string(), *l)).collect())
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 0.02, "{a} != {b}");
    }

    /// 280 BPM 노래를 205 로 늦춰 4박 → 140 → 102.5 로 적음
    #[test]
    fn tempo_and_halving() {
        let mut b = FlpBuilder::new("26.2.3.1", 205.0);
        b.channel(Ch::new(0, "C:\\a.wav").pitch(100)).channel(Ch::new(1, "C:\\b.wav"));
        let ms = |beats: f64, bpm: f64| (beats * 60000.0 / bpm) as f32;
        b.arrangement("", &[
            It::clip(0, 960, 96 * 16, 5000.0, 5000.0 + ms(16.0, 280.0)),
            It::clip(1, 0, 96 * 16, 0.0, ms(16.0, 186.0)),
            It::clip(1, 96 * 16, 96 * 8, 9000.0, 9000.0 + ms(8.0, 194.0)),
            It::clip(1, 96 * 40, 12, 9000.0, 9000.0 + ms(0.125, 186.0)),
        ]);
        let a = run(&b, &[]);
        let s = |f: &str| a.samples.iter().find(|s| s.file == f).unwrap();
        let t = &s("a.wav").tempos;
        assert_eq!(t.len(), 1);
        close(t[0].orig, 140.0);
        close(t[0].song, 102.5);
        close(s("a.wav").first, 10.0 * 60.0 / 205.0);
        assert_eq!(s("a.wav").pitch, 100);
        let t = &s("b.wav").tempos;
        assert_eq!(t.len(), 2, "{t:?}");
        close(t[0].orig, 186.0);
        close(t[1].orig, 194.0);
        assert_eq!(a.samples[0].file, "b.wav"); // 많이 쓰인 순서
    }

    #[test]
    fn joins_only_real_neighbours() {
        let mut b = FlpBuilder::new("26.2.3.1", 60.0);
        b.channel(Ch::new(0, "C:\\a.wav")).channel(Ch::new(1, "C:\\r.wav").reversed());
        b.arrangement("", &[
            It::clip(0, 0, 96, 0.0, 1000.0),
            It::clip(0, 96, 96, 1000.0, 2000.0),   // 이어짐
            It::clip(0, 192, 96, 1000.0, 2000.0),  // 같은 곳 반복
            It::clip(0, 480, 96, 2000.0, 3000.0),  // 원본은 이어지나 곡에서는 떨어짐
            It::clip(1, 0, 96, 0.0, 1000.0),
            It::clip(1, 96, 96, 1000.0, 2000.0),
        ]);
        let a = run(&b, &[("C:\\r.wav", 10.0)]);
        let s = |f: &str| a.samples.iter().find(|s| s.file == f).unwrap();
        let c = &s("a.wav").clips;
        assert_eq!(c.iter().map(|c| (c.t0, c.t1, c.joined)).collect::<Vec<_>>(), [(0.0, 2.0, 2), (2.0, 3.0, 1), (5.0, 6.0, 1)]);
        // 뒤집힌 소리의 0~2초 = 원래 방향의 10~8초
        let c = &s("r.wav").clips;
        assert_eq!((c.len(), c[0].s0, c[0].s1, c[0].joined), (1, 8.0, 10.0, 2));
    }

    #[test]
    fn muted_off_oneshot_and_patterns() {
        let mut b = FlpBuilder::new("26.2.3.1", 60.0);
        b.channel(Ch::new(0, "C:\\a.wav")).channel(Ch::new(1, "C:\\off.wav").disabled()).channel(Ch::new(2, ""));
        b.arrangement("", &[
            It::clip(0, 0, 96, 0.0, 1000.0).mute(),
            It::oneshot(0, 96, 96 * 4),
            It::clip(0, 960, 96, 500.0, 500.0),
            It::clip(1, 0, 96, 0.0, 1000.0),
            It::clip(2, 0, 96, 0.0, 1.0),
            It::pattern(1, 0, 96 * 8),
            It::clip(0, 96 * 100, 96, 0.0, 1000.0).mute(),
        ]);
        let mut a = run(&b, &[("C:\\a.wav", 1.5)]);
        assert_eq!(a.samples.len(), 1);
        let s = &a.samples[0];
        assert_eq!((s.muted, s.clips.len(), s.first), (2, 1, 1.0));
        assert_eq!((s.clips[0].t1, s.clips[0].s1, s.clips[0].ratio), (2.5, 1.5, None));
        assert_eq!(a.off, ["off.wav"]);
        assert_eq!(a.beats, 101.0); // 이상한 클립과 음소거된 클립도 길이에는 셈
        a.check_length(101.4);
        assert_eq!(a.issues.iter().map(|i| i.code).collect::<Vec<_>>(), ["clip_odd", "pattern_items"]);
        a.check_length(102.0);
        assert_eq!(a.issues.last().unwrap().code, "length_mismatch");
    }

    #[test]
    fn finds_stems_by_how_they_are_used() {
        let mut b = FlpBuilder::new("26.2.3.1", 60.0);
        for (i, p) in ["C:\\s\\VOX001.wav", "C:\\s\\VOX002.wav", "C:\\s\\VOX003.wav", "C:\\t\\VOX004.wav", "C:\\s\\loop.wav"].iter().enumerate() {
            b.channel(Ch::new(i as u16, p));
        }
        b.arrangement("", &[
            It::clip(0, 0, 96 * 8, 0.0, 8000.0),
            It::clip(4, 0, 96 * 8, 0.0, 8000.0), // 함께 처음부터: 우연일 수 있음
            It::clip(0, 96 * 20, 96 * 4, 20000.0, 24000.0),
            It::clip(1, 96 * 22, 96 * 4, 22000.0, 26000.0), // 겹치는 데서 같은 자리
            It::clip(3, 96 * 20, 96 * 4, 20000.0, 24000.0), // 다른 폴더
            It::clip(2, 96 * 20, 96 * 4, 9000.0, 13000.0),  // 다른 자리
        ]);
        let a = run(&b, &[]);
        let names: Vec<_> = a.stems.iter().map(|(i, j)| (a.samples[*i].file.as_str(), a.samples[*j].file.as_str())).collect();
        assert_eq!(names, [("VOX001.wav", "VOX002.wav")]);
    }

    #[test]
    fn piano_roll_in_song_time() {
        let mut b = FlpBuilder::new("26.2.3.1", 60.0);
        b.channel(Ch::new(0, "")).channel(Ch::new(1, "")).channel(Ch::new(2, "").disabled());
        // 같은 음을 두 채널로, 꺼진 채널, 스텝 시퀀서의 음
        b.pattern(3, "리드", &[(0, 96, 60, 0), (0, 96, 60, 1), (0, 96, 70, 2), (192, 0, 64, 0), (240, 144, 67, 0)]);
        b.arrangement("", &[
            It::pattern(3, 96 * 4, 96 * 4),
            It::pattern_part(3, 96 * 20, 96, 48),
            It::pattern(3, 0, 96 * 4).mute(),
            It::pattern(9, 0, 96),
        ]);
        let a = run(&b, &[]);
        assert_eq!(a.patterns.len(), 1);
        let p = &a.patterns[0];
        assert_eq!((p.name.as_str(), p.placed, p.muted, p.first), ("리드", 2, 1, 4.0));
        let got: Vec<_> = p.notes.iter().map(|n| (n.t0, n.t1, n.key)).collect();
        assert_eq!(got, [(4.0, 5.0, 60), (6.0, 6.25, 64), (6.5, 8.0, 67), (20.0, 20.5, 60)]);
        assert_eq!(p.spans, [(4.0, 8.0), (20.0, 20.5)]);
        assert!(!a.issues.iter().any(|i| i.code == "pattern_items"));
    }

    #[test]
    fn trims_silence_in_both_directions() {
        for rev in [false, true] {
            let mut b = FlpBuilder::new("26.2.3.1", 60.0);
            let c = Ch::new(0, "C:\\a.wav");
            b.channel(if rev { c.reversed() } else { c });
            // 8초 파일, 곡에서는 두 배 느리게 16초
            b.arrangement("", &[It::clip(0, 0, 96 * 16, 0.0, 8000.0)]);
            let mut a = run(&b, &[("C:\\a.wav", 8.0)]);
            let mono = (0..80000).map(|i| if (10000..60000).contains(&i) { (i as f32).sin() * 0.3 } else { 0.0 }).collect();
            trim_silence(&mut a.samples[0], &Sound { rate: 10000, mono }, 60.0);
            let c = &a.samples[0].clips[0];
            close(c.s0, 1.0);
            close(c.s1, 6.0);
            let want = if rev { (4.0, 14.0) } else { (2.0, 12.0) };
            close(c.t0, want.0);
            close(c.t1, want.1);
            close(a.samples[0].first, want.0);
        }
    }
}

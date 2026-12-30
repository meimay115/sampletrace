//! 완성곡의 맨 앞이 플레이리스트의 어디인지 찾기.
//!
//! 플레이리스트대로라면 소리가 언제 새로 시작하는지를 샘플의 파형과 음에서 셈하고, 완성곡에서
//! 소리가 시작하는 곳들과 가장 잘 겹치는 자리를 찾습니다. flp 에 적힌 구간 선택, 첫 클립, 길이는
//! 소리만으로 가르기 어려울 때 씁니다.

use crate::analyze::Analysis;
use crate::scene::{Peaks, PEAK_BLOCK, PEAK_RATE};
use serde::Serialize;

/// 겹쳐 볼 때의 한 칸 (초)
const HOP: f64 = 0.01;
/// 자리를 다듬을 때의 한 칸 (초)
const FINE: f64 = 0.002;
/// 박에서 이만큼 안쪽이면 그 박에서 시작한 것으로 봄 (초). mp3 로 바꾼 파일은 수십 ms 밀림
const NEAR: f64 = 0.06;
/// 이보다 낮으면 우연, 높으면 믿을 만함. 진짜 곡에서 바른 자리는 14~21, 엉뚱한 자리도 11 까지 나옴
const LOW: f64 = 6.0;
const HIGH: f64 = 13.0;
/// 완성곡 앞에 붙은 빈 곳은 이만큼까지 봄 (초)
const LEAD: f64 = 30.0;
/// 플레이리스트가 끝난 뒤에 남는 소리는 이만큼까지 봄 (초)
const TAIL: f64 = 15.0;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Found {
    /// 완성곡의 0초가 플레이리스트의 몇째 박인지. 앞에 빈 곳을 붙인 곡이면 음수
    pub beat: f64,
    /// 소리로 확인함
    pub sure: bool,
    /// 비슷하게 겹치는 다른 자리 (박). 잘 겹치는 순서로 셋까지
    pub others: Vec<f64>,
}

/// flp 에서 읽은 단서
#[derive(Clone, Copy, Debug, Default)]
pub struct Hints {
    /// 플레이리스트의 구간 선택 (박)
    pub range: Option<(f64, f64)>,
}

/// 플레이리스트를 처음부터 끝까지 뽑은 것으로 볼 만한 길이. 꼬리가 조금 붙을 수 있음
pub fn same_length(playlist: f64, song: f64) -> bool {
    (-0.5..TAIL).contains(&(song - playlist))
}

/// 칸마다 소리가 새로 커진 정도
fn rises(env: &[f32]) -> Vec<f32> {
    let mut s = env.to_vec();
    if s.is_empty() {
        return s;
    }
    let k = (s.len() - 1) * 98 / 100;
    let top = *s.select_nth_unstable_by(k, f32::total_cmp).1;
    let floor = (top * 0.03).max(1e-6);
    let l: Vec<f32> = env.iter().map(|x| (x + floor).ln()).collect();
    let r: Vec<f32> = (0..l.len()).map(|i| (l[i] - l[i.saturating_sub(1)].max(l[i.saturating_sub(2)])).clamp(0.0, 1.5)).collect();
    // 한 칸쯤 어긋나도 겹치게
    let at = |i: i64| r.get(i as usize).copied().unwrap_or(0.0);
    (0..r.len() as i64).map(|i| at(i) + 0.5 * (at(i - 1) + at(i + 1))).collect()
}

/// 완성곡의 크기. 칸마다의 평균
fn loudness(mono: &[f32], rate: u32, hop: f64) -> Vec<f32> {
    let n = (mono.len() as f64 / rate as f64 / hop) as usize;
    let at = |i: usize| ((i as f64 * hop * rate as f64) as usize).min(mono.len());
    (0..n).map(|i| mono[at(i)..at(i + 1)].iter().map(|x| x.abs()).sum::<f32>() / (at(i + 1) - at(i)).max(1) as f32).collect()
}

/// 플레이리스트대로 울렸을 때의 크기. 효과와 음량은 모르므로 대강
fn expected(a: &Analysis, peaks: &dyn Fn(&str) -> Option<std::sync::Arc<Peaks>>, hop: f64) -> Vec<f32> {
    let n = (a.secs / hop) as usize + 1;
    let mut env = vec![0.0f32; n];
    let pps = PEAK_RATE as f64 / PEAK_BLOCK as f64;
    // 파형을 모르면 시작한 뒤 잦아드는 소리로
    let hit = |env: &mut Vec<f32>, t: f64, w: f32| {
        let i = (t / hop) as usize;
        for (k, x) in env.iter_mut().skip(i).take((0.3 / hop) as usize).enumerate() {
            *x += w * (-(k as f64 * hop) / 0.08).exp() as f32;
        }
    };
    for s in &a.samples {
        let p = peaks(&s.path);
        for c in &s.clips {
            let Some(p) = &p else {
                hit(&mut env, c.t0, 0.5);
                continue;
            };
            let r = (c.s1 - c.s0) / (c.t1 - c.t0);
            let (i, j) = ((c.t0 / hop).ceil() as usize, ((c.t1 / hop) as usize).min(n));
            for (k, x) in env.iter_mut().enumerate().take(j).skip(i) {
                let d = (k as f64 * hop - c.t0) * r;
                let (x0, x1) = if s.reversed { (c.s1 - d - hop * r, c.s1 - d) } else { (c.s0 + d, c.s0 + d + hop * r) };
                let u = ((x0 * pps).max(0.0) as usize).min(p.0.len());
                let v = ((x1 * pps).max(0.0) as usize + 1).clamp(u, p.0.len());
                if v > u {
                    *x += p.0[u..v].iter().sum::<f32>() / (v - u) as f32;
                }
            }
        }
    }
    for t in a.patterns.iter().flat_map(|p| p.notes.iter()).map(|n| n.t0) {
        hit(&mut env, t, 0.2);
    }
    env
}

/// 박마다 되풀이되는 것을 뺌. 킥이나 하이햇은 어느 박에 놓아도 겹쳐서 자리를 가르지 못함
fn unpulse(v: &[f32], beat: f64) -> Vec<f32> {
    let n = v.len() as i64;
    (0..n)
        .map(|i| {
            let (mut s, mut c) = (0.0, 0.0f32);
            for k in (-8..=8).filter(|k| *k != 0) {
                if let Some(x) = usize::try_from(i + (k as f64 * beat).round() as i64).ok().and_then(|j| v.get(j)) {
                    s += x;
                    c += 1.0;
                }
            }
            v[i as usize] - s / c.max(1.0)
        })
        .collect()
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (mut s, n) = ([0.0f32; 8], a.len().min(b.len()));
    for (x, y) in a[..n].chunks_exact(8).zip(b[..n].chunks_exact(8)) {
        for k in 0..8 {
            s[k] += x[k] * y[k];
        }
    }
    let m = n / 8 * 8;
    s.iter().sum::<f32>() + a[m..n].iter().zip(&b[m..n]).map(|(x, y)| x * y).sum::<f32>()
}

/// 자리마다 얼마나 겹치는지. 우연이면 1 안팎
struct Match {
    want: Vec<f32>,
    got: Vec<f32>,
    /// want 의 제곱을 앞에서부터 더한 것
    sum: Vec<f64>,
    sigma: f64,
}
impl Match {
    fn new(want: Vec<f32>, mut got: Vec<f32>) -> Match {
        let n = got.len().max(1) as f32;
        let mean = got.iter().sum::<f32>() / n;
        got.iter_mut().for_each(|x| *x -= mean);
        let sigma = (dot(&got, &got) / n).sqrt().max(1e-9) as f64;
        let mut sum = vec![0.0; want.len() + 1];
        for (i, x) in want.iter().enumerate() {
            sum[i + 1] = sum[i] + (*x as f64).powi(2);
        }
        Match { want, got, sum, sigma }
    }
    /// 완성곡의 0초가 플레이리스트의 lag 칸일 때
    fn at(&self, lag: i64) -> f64 {
        let i = lag.max(0) as usize;
        let j = (-lag).max(0) as usize;
        if i >= self.want.len() || j >= self.got.len() {
            return 0.0;
        }
        let n = (self.want.len() - i).min(self.got.len() - j);
        let e = self.sum[i + n] - self.sum[i];
        // 겹치는 것이 거의 없는 자리는 세지 않음
        if e < 4.0 {
            return 0.0;
        }
        dot(&self.want[i..i + n], &self.got[j..j + n]) as f64 / (self.sigma * e.sqrt())
    }
}

/// `mono`: 완성곡. `peaks`: 샘플 경로의 파형. 없는 샘플은 시작하는 때만 봄
pub fn find(a: &Analysis, hints: &Hints, mono: &[f32], rate: u32, peaks: &dyn Fn(&str) -> Option<std::sync::Arc<Peaks>>) -> Found {
    let beat = 60.0 / a.bpm;
    let secs = mono.len() as f64 / rate as f64;
    let loud = loudness(mono, rate, HOP);
    let m = Match::new(unpulse(&rises(&expected(a, peaks, HOP)), beat / HOP), unpulse(&rises(&loud), beat / HOP));
    // 플레이리스트가 시작하기 전은 조용해야 하고, 끝난 뒤로는 꼬리만 남아야 함
    let mean = loud.iter().sum::<f32>() / loud.len().max(1) as f32;
    let quiet = loud.iter().take((LEAD.min(secs / 2.0) / HOP) as usize).take_while(|x| **x <= mean * 0.02).count() as i64;
    let last = ((a.secs - secs + TAIL).min(a.secs) / HOP) as i64;
    let lags: Vec<i64> = (-quiet - 2..last.max(1)).collect();
    let score: Vec<f64> = crate::engine::parallel(&lags.chunks(512).collect::<Vec<_>>(), |c| c.iter().map(|l| m.at(*l)).collect::<Vec<_>>()).concat();
    let around = |t: f64| {
        let k = (t / HOP).round() as i64 - lags[0];
        (k - 5..=k + 5).filter_map(|i| score.get(usize::try_from(i).ok()?)).cloned().fold(0.0, f64::max)
    };
    let (mut top, mut best) = (0, 0.0);
    for (i, s) in score.iter().enumerate() {
        if *s > best {
            (top, best) = (lags[i], *s);
        }
    }
    let at = top as f64 * HOP;
    // 가장 좋은 자리에서 떨어진 곳 가운데 가장 좋은 것
    let next = lags.iter().zip(&score).filter(|(l, _)| (**l - top).abs() > 8).map(|(_, s)| *s).fold(0.0, f64::max);
    let zero = around(0.0);
    if std::env::var_os("SAMPLETRACE_DEBUG").is_some() {
        eprintln!("시작 자리: {:.2}박 {best:.1}, 다음 {next:.1}, 맨 앞 {zero:.1}, 완성곡 {secs:.1}초, 플레이리스트 {:.1}초", at / beat, a.secs);
    }

    let whole = same_length(a.secs, secs);
    let others = |but: f64| {
        let mut left: Vec<(f64, f64)> = lags.iter().zip(&score).filter(|(_, s)| **s >= LOW.max(best * 0.75)).map(|(l, s)| (*l as f64 * HOP / beat, *s)).collect();
        left.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut out: Vec<f64> = vec![];
        for (b, _) in left {
            if (b - but).abs() > 1.5 && out.iter().all(|x| (x - b).abs() > 1.5) && out.len() < 3 {
                out.push(if (b - b.round()).abs() * beat < NEAR { b.round() } else { b });
            }
        }
        out
    };
    let ok = |beat: f64, sure: bool| Found { beat, sure, others: others(beat) };
    // 맨 앞에서 시작하는 곡이 대부분이라, 뚜렷이 나은 곳이 있을 때만 옮김
    if best >= LOW && zero > best * 0.9 {
        return ok(0.0, zero >= HIGH);
    }
    let clear = best >= HIGH && best > next * 1.1 || best >= 9.0 && best > next * 1.3;
    if whole && (best < zero * 1.5 || !clear) {
        return ok(0.0, false);
    }
    if clear {
        return ok(refine(a, mono, rate, peaks, at) / beat, true);
    }
    // 소리만으로는 모를 때: 구간 선택, 끝을 맞춘 자리, 첫 클립의 마디
    let first = a.samples.iter().filter(|s| !s.clips.is_empty()).map(|s| s.first).chain(a.patterns.iter().map(|p| p.first)).fold(f64::INFINITY, f64::min);
    let range = hints.range.filter(|r| (0.0..TAIL + 0.5).contains(&(secs + 0.5 - (r.1 - r.0) * beat))).map(|r| r.0);
    let bar = first.is_finite().then(|| (first / beat / 4.0 + 1e-6).floor() * 4.0);
    let tail = ((a.secs - secs) / beat).round();
    let clues: Vec<f64> = range.into_iter().chain(bar).chain([tail, 0.0]).collect();
    if best >= LOW {
        // 겹치는 정도가 비슷한 것 가운데 단서가 있는 것
        if let Some(b) = clues.iter().find(|b| around(**b * beat) > best * 0.85) {
            return ok(*b, false);
        }
        if best >= HIGH {
            return ok(refine(a, mono, rate, peaks, at) / beat, false);
        }
    }
    // 견줄 만한 소리가 없음. 첫 클립의 마디와 끝을 맞춘 자리가 같으면 그곳
    ok(range.or(bar.filter(|b| (b - tail).abs() < 1.5)).unwrap_or(0.0), false)
}

/// 맞춰 놓은 자리(초)에서 완성곡을 토막토막 다시 겹쳐 보아, 어디부터 어긋나는지. 템포가 바뀌거나 중간을 자른 곡
pub fn drift(a: &Analysis, mono: &[f32], rate: u32, peaks: &dyn Fn(&str) -> Option<std::sync::Arc<Peaks>>, at: f64) -> Option<f64> {
    const PART: usize = 2400;
    const STEP: usize = 1200;
    const FAR: i64 = 3000;
    let beat = 60.0 / a.bpm;
    let want = unpulse(&rises(&expected(a, peaks, HOP)), beat / HOP);
    let got = unpulse(&rises(&loudness(mono, rate, HOP)), beat / HOP);
    let lag = (at / HOP).round() as i64;
    // 토막마다 (시각, 이 자리의 겹침, 다른 자리 가운데 가장 큰 겹침, 그 자리까지)
    let starts: Vec<usize> = (0..got.len().saturating_sub(PART)).step_by(STEP).collect();
    let parts = crate::engine::parallel(&starts, |&j| {
        let mut g = got[j..j + PART].to_vec();
        let mean = g.iter().sum::<f32>() / PART as f32;
        g.iter_mut().for_each(|x| *x -= mean);
        let sigma = (dot(&g, &g) / PART as f32).sqrt().max(1e-9);
        let score = |d: i64| -> f64 {
            let w = usize::try_from(j as i64 + lag + d).ok().and_then(|i| want.get(i..i + PART));
            let e = w.map_or(0.0, |w| dot(w, w));
            if e < 4.0 { 0.0 } else { (dot(w.unwrap(), &g) / (sigma * e.sqrt())) as f64 }
        };
        let near = (-4..=4).map(score).fold(0.0, f64::max);
        let far = (-FAR..=FAR).filter(|d| d.abs() > 12).map(|d| (d, score(d))).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        (j as f64 * HOP, near, far.1, far.0)
    });
    if std::env::var_os("SAMPLETRACE_DEBUG").is_some() {
        for p in &parts {
            eprintln!("  {:.0}초 {:.1} / {:.1} ({:.2}초)", p.0, p.1, p.2, p.3 as f64 * HOP);
        }
    }
    // 세 토막 넘게 이어서, 같은 만큼 옮겨야 훨씬 잘 겹칠 때만
    let off = |p: &(f64, f64, f64, i64)| p.2 >= 8.0 && p.2 > p.1 * 2.0;
    parts.windows(3).find(|w| w.iter().all(off) && w.iter().all(|p| (p.3 - w[0].3).abs() <= 3)).map(|w| w[0].0 + if w[0].0 > 0.0 { PART as f64 * HOP / 2.0 } else { 0.0 })
}

/// 박에 가까우면 그 박, 아니면 더 잘게 재서
fn refine(a: &Analysis, mono: &[f32], rate: u32, peaks: &dyn Fn(&str) -> Option<std::sync::Arc<Peaks>>, at: f64) -> f64 {
    let beat = 60.0 / a.bpm;
    let k = (at / beat).round() * beat;
    if (at - k).abs() < NEAR.min(beat * 0.2) {
        return k;
    }
    let m = Match::new(unpulse(&rises(&expected(a, peaks, FINE)), beat / FINE), unpulse(&rises(&loudness(mono, rate, FINE)), beat / FINE));
    let c = (at / FINE).round() as i64;
    let l = (c - 15..=c + 15).max_by(|x, y| m.at(*x).total_cmp(&m.at(*y))).unwrap_or(c);
    l as f64 * FINE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    const RATE: u32 = 8000;

    /// 앞 16박이 빈 120 BPM 곡: 소리마다 울리는 때가 다른 샘플 셋
    fn song() -> (Analysis, HashMap<String, Arc<Peaks>>, Vec<f32>) {
        let mut b = FlpBuilder::new("24.2.2.1", 120.0);
        let mut seed = 7u32;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 12) as f32 / (1u32 << 20) as f32
        };
        let mut sounds = vec![];
        for i in 0..3u16 {
            b.channel(Ch::new(i, &format!("C:\\s\\{i}.wav")));
            // 20초짜리 소리. 0.1~0.6초마다 새로 울림
            let mut v = vec![0.0f32; 20 * RATE as usize];
            let mut t = 0.0;
            while t < 19.9 {
                let (at, w) = ((t * RATE as f32) as usize, 0.2 + rnd());
                for k in 0..RATE as usize / 2 {
                    if let Some(x) = v.get_mut(at + k) {
                        *x += w * (-(k as f32) / 500.0).exp() * if k % 8 < 4 { 1.0 } else { -1.0 };
                    }
                }
                t += 0.1 + 0.5 * rnd();
            }
            sounds.push(v);
        }
        // (채널, 부터, 길이, 원본) 박. 1박은 0.5초
        let at = [(0u16, 16, 32, 0.0), (1, 48, 16, 4.0), (2, 56, 24, 1.0), (0, 80, 32, 0.0), (1, 112, 24, 9.0)];
        b.arrangement("", &at.map(|(c, p, n, s)| It::clip(c, p * 96, n * 96, s * 1000.0, s * 1000.0 + n as f32 * 500.0)));
        let a = crate::analyze::analyze(&crate::flp::parse(&b.build()).unwrap(), &HashMap::new());
        let mut mix = vec![0.0f32; 68 * RATE as usize];
        for (c, p, n, s) in at {
            for k in 0..n as usize * RATE as usize / 2 {
                mix[p as usize * RATE as usize / 2 + k] += sounds[c as usize].get((s * RATE as f32) as usize + k).copied().unwrap_or(0.0);
            }
        }
        // 파형은 44.1kHz 로 잼
        let up = |v: &[f32]| (0..v.len() * 441 / 80).map(|i| v[i * 80 / 441]).collect::<Vec<_>>();
        let peaks = (0..3).map(|i| (format!("C:\\s\\{i}.wav"), Arc::new(Peaks::from_mono(&up(&sounds[i]))))).collect();
        (a, peaks, mix)
    }

    #[test]
    fn finds_where_the_song_starts() {
        let (a, peaks, mix) = song();
        let sec = RATE as usize;
        let go = |m: &[f32]| find(&a, &Hints::default(), m, RATE, &|p| peaks.get(p).cloned());
        // 처음부터 끝까지
        assert_eq!(go(&mix).beat, 0.0);
        // 빈 앞을 자르고 16박째부터, 중간부터
        let is = |f: Found| (f.beat, f.sure);
        assert_eq!(is(go(&mix[8 * sec..])), (16.0, true));
        assert_eq!(is(go(&mix[20 * sec..60 * sec])), (40.0, true));
        // 박에 맞지 않게 잘린 곡
        let f = go(&mix[8 * sec + sec / 5..]);
        assert!(f.sure && (f.beat - 16.4).abs() < 0.02, "{f:?}");
        // 앞에 빈 3초를 붙인 곡
        let mut m = vec![0.0; 3 * sec];
        m.extend(&mix);
        assert_eq!(is(go(&m)), (-6.0, true));
    }

    #[test]
    fn tells_where_it_drifts() {
        let (a, peaks, mix) = song();
        let sec = RATE as usize;
        let go = |m: &[f32], at: f64| drift(&a, m, RATE, &|p| peaks.get(p).cloned(), at);
        assert_eq!(go(&mix, 0.0), None);
        assert_eq!(go(&mix[8 * sec..], 8.0), None);
        // 10초부터 3초를 잘라 낸 곡
        let cut = [&mix[..10 * sec], &mix[13 * sec..]].concat();
        let t = go(&cut, 0.0).unwrap();
        assert!((0.0..=36.0).contains(&t), "{t}");
        assert_eq!(go(&[], 0.0), None);
    }

    #[test]
    fn says_so_when_it_cannot_tell() {
        let (a, peaks, mix) = song();
        // 상관없는 소리
        let noise: Vec<f32> = (0..40 * RATE).map(|i| ((i as f32 * 0.7).sin() * (i as f32 * 0.00031).sin()).abs()).collect();
        let f = find(&a, &Hints { range: Some((24.0, 104.0)) }, &noise, RATE, &|p| peaks.get(p).cloned());
        assert_eq!((f.beat, f.sure), (24.0, false));
        assert!(!find(&a, &Hints::default(), &[], RATE, &|_| None).sure);
        // 파형을 하나도 몰라도 멈추지 않음
        find(&a, &Hints::default(), &mix, RATE, &|_| None);
    }
}

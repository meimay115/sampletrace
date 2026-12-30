//! 화면을 넘기는 곳(구간의 첫 박) 찾기
//!
//! 여러 샘플이 함께 시작하거나 바뀌는 박에 점수를 주고, 8마디씩 이어지면서 점수가 높은 자리를
//! 가장 많이 지나는 길을 고릅니다. 짧은 구간에는 벌점이 있어서, 2마디를 끼워 넣은 곳처럼
//! 뒤가 함께 밀린 때에만 8마디보다 짧게 끊습니다. 보이지 않는 원샷(크래시 등)도 셉니다.

use crate::analyze::Analysis;

/// 새 구간의 표시를 볼 때 쓰는 길이 (8마디)
const PHRASE: f64 = 32.0;
/// 박에서 이만큼 안쪽이면 그 박에 시작한 것으로 봄
const NEAR: f64 = 0.13;

/// 샘플마다의 클립 (시작 박, 끝 박). 시작 순서
type Lines = Vec<Vec<(f64, f64)>>;

pub struct Guess {
    /// 박. 첫 값은 0
    pub pages: Vec<f64>,
    /// 그 가운데 구간의 첫 박
    pub cuts: Vec<f64>,
    /// 근거가 적어 틀릴 수 있음
    pub weak: bool,
}

fn scores(lines: &Lines, n: usize) -> Vec<f64> {
    let mut s = vec![0.0; n + 1];
    let mut add = |t: f64, w: f64| {
        let k = t.round();
        if (t - k).abs() < NEAR && k >= 0.0 && k as usize <= n {
            s[k as usize] += w;
        }
    };
    let part = |x: f64| x.min(PHRASE) / PHRASE;
    for l in lines {
        let mut last = -PHRASE;
        for (i, &(a, b)) in l.iter().enumerate() {
            // 오랜만에 나온 것일수록, 길게 이어지는 것일수록 새 구간의 표시
            add(a, part(a - last) * (0.4 + 0.6 * part(b - a)));
            last = a;
            let rest = l.get(i + 1).map_or(f64::INFINITY, |x| x.0) - b;
            if rest > 4.0 {
                add(b, 0.5 * part(b - a) * part(rest));
            }
        }
    }
    s.into_iter().map(|x| 1.0 - (-x / 1.5f64).exp()).collect()
}

/// page 박보다 짧게 끊을 때의 벌점. 반으로 끊는 것은 뒤가 밀리지 않는 한 손해가 되게 함
fn cost(len: usize, page: usize) -> f64 {
    let wide = page > 32;
    match len {
        l if l == page => 0.15,
        32 => 0.6,
        16 => if wide { 0.8 } else { 0.55 },
        8 => if wide { 0.9 } else { 0.7 },
        24 | 48 => 0.8,
        l if l % 4 == 0 => 1.0,
        _ => 1.5,
    }
}

fn path(s: &[f64], page: usize) -> Vec<usize> {
    let n = s.len() - 1;
    let mut best = vec![f64::NEG_INFINITY; n + 1];
    let mut from = vec![0; n + 1];
    best[0] = 0.0;
    for b in 1..=n {
        for len in 1..=page.min(b) {
            let a = b - len;
            let v = best[a]
                + match (a, b) {
                    // 끝은 어디서 끝나도 됨
                    (_, b) if b == n => 0.0,
                    // 첫 구간은 앞이 잘린 것일 수 있어 덜 따짐
                    (0, b) => s[b] - if len == page { 0.15 } else if len % 4 == 0 { 0.3 } else { 0.5 },
                    (_, b) => s[b] - cost(len, page),
                };
            if v > best[b] {
                (best[b], from[b]) = (v, a);
            }
        }
    }
    let mut out = vec![];
    let mut b = n;
    while b > 0 {
        b = from[b];
        out.push(b);
    }
    out.reverse();
    if out.is_empty() { vec![0] } else { out }
}

fn weak(s: &[f64], pages: &[usize]) -> bool {
    let q: Vec<i64> = pages.iter().filter(|p| **p > 0).map(|p| *p as i64).collect();
    if q.is_empty() {
        return false;
    }
    // 모두를 몇 박 옮겨도 점수가 비슷하면 이 자리라고 할 근거가 없음
    let mean = |d: i64| q.iter().filter_map(|p| s.get(usize::try_from(p + d).ok()?)).sum::<f64>() / q.len() as f64;
    let here = mean(0);
    let other = (-16..=16).filter(|d| *d != 0).map(mean).fold(0.0, f64::max);
    here < 0.25 || other > here * 0.6
}

/// bars 마디짜리 화면. 4마디는 8마디로 찾은 것을 반으로 나눔
fn find(lines: &Lines, beats: f64, bars: usize) -> Guess {
    let s = scores(lines, (beats - 1e-6).ceil().max(1.0) as usize);
    let page = bars.max(8) * 4;
    let p = path(&s, page);
    let pages: Vec<f64> = p.iter().map(|b| *b as f64).collect();
    let cuts = starts(&pages, &[], bars.max(8));
    let pages = if bars < 8 { fill(&cuts, beats, bars) } else { pages };
    Guess { weak: weak(&s, &p), pages, cuts }
}

/// 구간의 첫 박들: 정해 둔 곳(known)과, 앞 화면이 꽉 차지 않은 채 넘어간 곳
pub fn starts(pages: &[f64], known: &[f64], bars: usize) -> Vec<f64> {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
    (0..pages.len())
        .filter(|&i| i == 0 || !near(pages[i] - pages[i - 1], bars as f64 * 4.0) || known.iter().any(|m| near(*m, pages[i])))
        .map(|i| pages[i])
        .collect()
}

/// 구간마다 첫 박부터 bars 마디씩 나눔
pub fn fill(cuts: &[f64], end: f64, bars: usize) -> Vec<f64> {
    let page = bars as f64 * 4.0;
    let mut out = vec![];
    for (i, &a) in cuts.iter().enumerate() {
        let b = cuts.get(i + 1).copied().unwrap_or(end);
        out.push(a);
        let mut t = a + page;
        // 한 박도 남지 않는 자투리는 만들지 않음
        while t < b - 1.0 {
            out.push(t);
            t += page;
        }
    }
    out
}

/// secs: 완성곡의 길이
pub fn guess(a: &Analysis, secs: f64, bars: usize) -> Guess {
    let beat = 60.0 / a.bpm;
    let lines = a
        .samples
        .iter()
        .map(|s| {
            let mut l: Vec<(f64, f64)> = s.clips.iter().map(|c| (c.t0 / beat - a.phase, c.t1 / beat - a.phase)).collect();
            l.sort_by(|a, b| a.0.total_cmp(&b.0));
            l
        })
        .collect();
    let mut g = find(&lines, secs / beat - a.phase, bars);
    if a.phase > 0.0 {
        let shift = |v: &mut Vec<f64>| v.iter_mut().filter(|p| **p > 0.0).for_each(|p| *p += a.phase);
        shift(&mut g.pages);
        shift(&mut g.cuts);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 구간의 시작들로 곡을 만듦: 구간마다 샘플이 바뀌고 크래시가 울림
    fn song(at: &[f64], end: f64) -> Lines {
        let mut l: Lines = vec![vec![]; 5];
        for (i, &a) in at.iter().enumerate() {
            let b = at.get(i + 1).copied().unwrap_or(end);
            l[i % 3].push((a, b));
            l[3].push((a, a + 8.0));
        }
        // 박마다 울리는 킥은 근거가 되지 않아야 함
        l[4] = (0..end as usize).map(|k| (k as f64, k as f64 + 0.4)).collect();
        l
    }

    #[test]
    fn pickup_and_inserted_bars() {
        let at = [0.0, 13.0, 45.0, 77.0, 109.0, 117.0, 149.0, 181.0, 197.0, 229.0];
        let g = find(&song(&at, 250.0), 250.0, 8);
        assert_eq!(g.pages, at);
        assert!(!g.weak);
    }

    #[test]
    fn long_sections_are_cut_every_eight_bars() {
        let g = find(&song(&[0.0, 12.0, 108.0], 172.0), 172.0, 8);
        assert_eq!(g.pages, [0.0, 12.0, 44.0, 76.0, 108.0, 140.0]);
    }

    #[test]
    fn nothing_to_go_by() {
        let g = find(&vec![vec![(0.0, 100.0)]], 100.0, 8);
        assert_eq!(g.pages, [0.0, 32.0, 64.0, 96.0]);
        assert!(g.weak);
        assert_eq!(find(&vec![], 0.0, 8).pages, [0.0]);
    }

    #[test]
    fn four_and_sixteen_bars() {
        let at = [0.0, 13.0, 45.0, 77.0, 109.0, 117.0, 149.0, 181.0];
        let l = song(&at, 213.0);
        assert_eq!(find(&l, 213.0, 4).pages, [0.0, 13.0, 29.0, 45.0, 61.0, 77.0, 93.0, 109.0, 117.0, 133.0, 149.0, 165.0, 181.0, 197.0]);
        assert_eq!(find(&l, 213.0, 16).pages, [0.0, 13.0, 77.0, 109.0, 117.0, 181.0]);
    }

    #[test]
    fn first_beats_survive_a_change_of_length() {
        // 108~116 은 2마디, 116~132 는 4마디짜리 구간
        let p = vec![0.0, 12.0, 44.0, 76.0, 108.0, 116.0, 132.0, 164.0, 196.0];
        let cuts = starts(&p, &[164.0], 8);
        assert_eq!(cuts, [0.0, 12.0, 116.0, 132.0, 164.0]);
        let wide = fill(&cuts, 228.0, 16);
        assert_eq!(wide, [0.0, 12.0, 76.0, 116.0, 132.0, 164.0]);
        let fine = fill(&cuts, 228.0, 4);
        assert!(p.iter().all(|x| fine.contains(x)));
        // 4마디 화면에서는 4마디짜리 구간이 꽉 찬 화면이라, 첫 박을 따로 기억해야 되돌아옴
        assert_eq!(fill(&starts(&fine, &cuts, 4), 228.0, 8), p);
        assert_eq!(fill(&starts(&wide, &cuts, 16), 228.0, 8), p);
    }
}

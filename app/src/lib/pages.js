// 화면을 넘기는 곳 고치기. 모두 박 단위이고 pages[0] 은 늘 0
// marks: 손으로 정한 첫 박. cuts: 구간의 첫 박 (자동으로 찾은 것까지). 둘 다 pages 가운데 일부
const EPS = 1e-3;
const same = (a, b) => Math.abs(a - b) < EPS;

/**
 * to 를 '첫 박'으로 정함. 뒤의 넘김 지점은 다음에 정해 둔 첫 박까지 같은 만큼 따라 움직임
 * page: 한 화면의 박 수
 * from: 끌어 온 지점의 번호. 새로 찍은 것이면 -1
 */
export function first({ pages, marks, cuts = [] }, from, to, end, page = 32) {
  const old = pages[from];
  const others = marks.filter((m) => from < 0 || !same(m, old));
  const at = from > 0 ? old : to;
  const stop = Math.min(end, ...others.filter((m) => m > at + EPS));
  to = Math.max(1, Math.min(to, stop - 1));
  // from 은 뒤를 밀 기준. 끌어 온 것은 자리를 옮기므로 앞쪽에 남기지 않음
  let keep = from - 1;
  if (from < 1) {
    // 새로 찍은 것: 가까운 지점을 옮긴 것으로 봄. 앞의 것이 더 가까우면 그것은 두고 뒤만 밂
    const i = pages.findLastIndex((p) => p < to + EPS);
    const next = pages[i + 1];
    from = next !== undefined && next < stop && next - to <= to - pages[i] ? i + 1 : i;
    keep = i;
  }
  const by = to - pages[from];
  const after = pages[from];
  const head = pages.filter((p, i) => i <= keep && p < to - EPS);
  const out = [...head, to];
  for (const p of pages.slice(from + 1)) {
    if (p >= stop - EPS) break;
    const q = p + by;
    if (q > to + EPS && q <= stop - (stop < end ? 4 : 1)) out.push(q);
  }
  // 앞으로 당겨 빈 곳은 한 화면씩 채움. 한 마디 안쪽으로 남는 것은 그 화면을 조금 길게 둠
  while (stop - out.at(-1) > page + 4 + EPS) out.push(out.at(-1) + page);
  if (stop < end) out.push(...pages.filter((p) => p >= stop - EPS));
  const here = (list) => [...new Set(list)].filter((m) => out.some((p) => same(p, m))).sort((a, b) => a - b);
  const moved = cuts.filter((c) => keep === from || !same(c, after)).map((c) => (c > after + EPS && c < stop - EPS ? c + by : c));
  return { pages: out, marks: here([...others.filter((m) => m < to - EPS || m >= stop - EPS), to]), cuts: here([...moved, to]) };
}

/** 하나만 옮기거나 더함 */
export function only({ pages, marks, cuts = [] }, from, to) {
  const old = pages[from];
  const rest = pages.filter((p, i) => i !== from && !same(p, to));
  const stay = (m) => from < 0 || !same(m, old);
  return { pages: [...rest, to].sort((a, b) => a - b), marks: marks.filter(stay), cuts: [...cuts.filter((c) => stay(c) && !same(c, to)), to].sort((a, b) => a - b) };
}

export function remove({ pages, marks, cuts = [] }, i) {
  const stay = (m) => !same(m, pages[i]);
  return { pages: pages.filter(stay), marks: marks.filter(stay), cuts: cuts.filter(stay) };
}

/** t 앞에서 가장 가까운 넘김 지점. 마디는 여기서부터 셈 */
export function base(pages, t) {
  return pages.findLast((p) => p <= t + EPS) ?? 0;
}
/** t 에 가장 가까운 마디의 시작 */
export function nearBar(pages, t, bar) {
  const a = base(pages, t);
  const b = pages.find((p) => p > t + EPS) ?? Infinity;
  const x = a + Math.round((t - a) / bar) * bar;
  return b - t < Math.abs(x - t) ? b : Math.min(x, b);
}

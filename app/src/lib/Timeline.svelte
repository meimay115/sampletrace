<script>
  import { t as tr, mmss } from './i18n.svelte.js';
  import { first, nearBar, only, remove } from './pages.js';
  let { v, wave = [], t = 0, sel = null, onseek, onpages, onrange, onbars, onparts, onopen, onstart } = $props();
  let canvas = $state();
  let w = $state(800);
  let h = $state(120);
  let from = $state(0);
  let len = $state(0); // 0 이면 전체
  let drag = $state(null); // { kind, i, to, one, a, b }. to 는 박
  let hover = $state(-1);
  let edge = $state(false);

  const RULER = 18;
  // 파트 이름표가 놓이는 높이. 파트가 없으면 0
  const TAGS = $derived(v.parts.length ? 18 : 0);
  const parts = $derived(v.parts.map((p, i) => (drag?.kind === 'part' && drag.i === i ? { ...p, at: drag.to * beat } : p)));
  const beat = $derived(60 / v.bpm);
  const bar = $derived(beat * 4);
  const bars4 = $derived(Math.floor(v.start + 1e-6) / 4);
  const span = $derived(len || v.secs);
  const start = $derived(Math.max(0, Math.min(from, v.secs - span)));
  /** 가장 가까운 박. 곡이 박 중간에서 시작하면 그만큼 밀림 */
  const snap = (s) => Math.round((s - v.phase) / beat) + v.phase / beat;
  const X = (s) => ((s - start) / span) * w;
  const S = (x) => start + (x / w) * span;
  // 넘김 지점은 박으로 셈
  const now = $derived({ pages: v.pages.map((p) => p / beat), marks: v.marks.map((p) => p / beat), cuts: v.cuts.map((p) => p / beat) });
  const end = $derived(v.secs / beat);
  const put = (i, to, one) => (one ? only(now, i, to) : first(now, i, to, end, v.settings.bars * 4));
  const shown = $derived(drag?.kind === 'page' && drag.to !== null ? put(drag.i, drag.to, drag.one) : now);
  const pages = $derived(shown.pages.map((p) => p * beat));
  // 마디를 셀 때의 구간 시작
  const grid = $derived(pages.map((p, i) => (i ? p : v.phase)));
  const send = (r) => onpages(...[r.pages, r.marks, r.cuts].map((l) => l.map((p) => p * beat)));
  /** 재생선 자리를 첫 박으로 */
  export function markHere() {
    const to = snap(t);
    if (to >= 1 && to < end - 1) send(put(-1, to, false));
  }
  const range = $derived(
    drag?.kind === 'range' ? [Math.min(drag.a, drag.b), Math.max(drag.a, drag.b)] : v.range ? v.range.map((b) => b * beat) : null,
  );

  $effect(() => {
    // 재생선이 화면을 벗어나면 따라감
    if (len && !drag && (t < start || t > start + span)) from = Math.max(0, t - span * 0.1);
  });

  $effect(() => {
    if (!canvas) return;
    const k = window.devicePixelRatio || 1;
    canvas.width = Math.round(w * k);
    canvas.height = Math.round(h * k);
    const g = canvas.getContext('2d');
    g.scale(k, k);
    const css = getComputedStyle(document.documentElement);
    const c = (n) => css.getPropertyValue(n).trim();
    g.fillStyle = c('--panel');
    g.fillRect(0, 0, w, h);

    // 눈금: 마디는 그 구간의 첫 박부터 셈. 너무 촘촘하면 건너뜀
    let step = 1;
    while ((bar * step * w) / span < 46) step *= 2;
    const beats = (beat * w) / span > 7;
    const bars = (bar * w) / span > 7;
    g.font = '11px system-ui';
    g.textBaseline = 'middle';
    let free = -1e9;
    grid.forEach((p, i) => {
      const e = Math.min(pages[i + 1] ?? v.secs, start + span);
      if (e < start) return;
      for (let k = Math.max(0, Math.floor((start - p) / bar)); p + k * bar < e - 1e-6; k++) {
        const x = X(p + k * bar);
        if (bars) {
          g.fillStyle = '#ffffff24';
          g.fillRect(x, RULER, 1, h);
          if (beats) {
            g.fillStyle = '#ffffff0c';
            for (let j = 1; j < 4 && p + k * bar + j * beat < e - 1e-6; j++) g.fillRect(X(p + k * bar + j * beat), RULER, 1, h);
          }
        }
        if (k % step || x < free) continue;
        g.fillStyle = c('--line');
        g.fillRect(x, RULER - 5, 1, 5);
        g.fillStyle = c('--muted');
        g.fillText(mmss(p + k * bar), x + 3, RULER / 2);
        free = x + 38;
      }
    });
    if (range) {
      g.fillStyle = '#f2c14e55';
      g.fillRect(X(range[0]), 0, X(range[1]) - X(range[0]), RULER);
    }

    const top = RULER + 12;
    const lane = h - 16 - TAGS;
    const mid = (top + lane - 6) / 2;
    const half = (lane - 6 - top) / 2;
    const n = wave.length;
    for (let x = 0; x < w; x++) {
      const a = Math.floor((S(x) / v.secs) * n);
      const b = Math.max(a + 1, Math.floor((S(x + 1) / v.secs) * n));
      let m = 0;
      for (let i = a; i < b && i < n; i++) m = Math.max(m, wave[i]);
      const s = S(x);
      const out = range && (s < range[0] || s > range[1]);
      g.fillStyle = out ? '#4a4f58' : s <= t ? '#d5d9df' : '#7d848f';
      const y = Math.max(0.5, m * half);
      g.fillRect(x, mid - y, 1, y * 2);
    }
    // 고른 줄이 나오는 곳
    g.fillStyle = c('--panel-2');
    g.fillRect(0, lane, w, 10);
    if (sel) {
      g.fillStyle = '#' + sel.color;
      g.save();
      g.filter = 'brightness(1.5)';
      for (const [a, b] of sel.spans) if (b > start && a < start + span) g.fillRect(X(a), lane, Math.max(1, X(b) - X(a)), 10);
      g.restore();
    }
    // 넘김 지점
    pages.forEach((p, i) => {
      const x = X(p);
      if (x < -8 || x > w + 8) return;
      const mark = shown.marks.some((m) => Math.abs(m * beat - p) < 1e-3);
      g.fillStyle = c('--mark');
      g.globalAlpha = i === hover || mark ? 1 : 0.7;
      g.fillRect(x - (mark ? 1 : 0.5), RULER, mark ? 2 : 1, lane - RULER);
      if (mark) {
        // 첫 박으로 정한 곳: 깃발에 1
        g.fillRect(x - 1, RULER, 13, 13);
        g.fillStyle = '#1c1608';
        g.font = '700 11px system-ui';
        g.fillText('1', x + 2.5, RULER + 7);
        g.globalAlpha = 1;
        return;
      }
      g.beginPath();
      g.moveTo(x - 6, RULER);
      g.lineTo(x + 6, RULER);
      g.lineTo(x, RULER + 9);
      g.fill();
      g.globalAlpha = 1;
    });
    // 파트
    parts.forEach((p, i) => {
      const [a, b] = [Math.max(-4, X(p.at)), Math.min(w, X(parts[i + 1]?.at ?? v.secs))];
      if (b <= 0 || a >= w) return;
      const y = h - TAGS;
      g.fillStyle = p.at <= t + 1e-3 && t < (parts[i + 1]?.at ?? Infinity) - 1e-3 ? '#4a4334' : c('--panel-2');
      g.fillRect(a + 1, y, b - a - 1, 15);
      g.fillStyle = c('--mark');
      g.fillRect(a, y, 3, 15);
      g.save();
      g.beginPath();
      g.rect(a, y, b - a - 4, 15);
      g.clip();
      g.fillStyle = c('--text');
      g.fillText(p.artist || v.artist, Math.max(a, 0) + 8, y + 8);
      g.restore();
    });
    g.fillStyle = c('--accent');
    g.fillRect(X(t) - 1, 0, 2, h);
  });

  const near = (x) => {
    let best = -1;
    pages.forEach((p, i) => {
      if (i > 0 && Math.abs(X(p) - x) < 8 && (best < 0 || Math.abs(X(p) - x) < Math.abs(X(pages[best]) - x))) best = i;
    });
    return best;
  };
  const tag = (x, y) => (TAGS && y >= h - TAGS - 1 ? parts.findIndex((p, i) => i > 0 && Math.abs(X(p.at) + 1 - x) < 7) : -1);
  const at = (e) => {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  function down(e) {
    if (e.button !== 0) return;
    const [x, y] = at(e);
    canvas.setPointerCapture(e.pointerId);
    if (y < RULER - 2) {
      const a = nearBar(grid, S(x), bar);
      drag = { kind: 'range', a, b: a, x };
      return;
    }
    const k = tag(x, y);
    const i = y < RULER + 14 ? near(x) : -1;
    if (k > 0) drag = { kind: 'part', i: k, x, to: v.parts[k].at / beat, was: v.parts[k].at / beat };
    else if (i > 0) drag = { kind: 'page', i, x, to: null, one: e.shiftKey };
    else {
      drag = { kind: 'seek' };
      onseek(Math.max(0, Math.min(S(x), v.secs)));
    }
  }
  function move(e) {
    const [x, y] = at(e);
    if (!drag) {
      hover = y >= RULER - 2 && y < RULER + 14 ? near(x) : -1;
      edge = tag(x, y) > 0;
      return;
    }
    if (drag.kind === 'range') drag = { ...drag, b: Math.min(nearBar(grid, S(x), bar), v.secs) };
    else if (drag.kind === 'page') {
      const to = Math.max(1, Math.min(snap(S(x)), end - 1));
      if (drag.to !== null || Math.abs(x - drag.x) > 3) drag = { ...drag, to, one: e.shiftKey };
    }
    else if (drag.kind === 'part') {
      // 앞뒤 파트를 넘어가지 않게
      const [a, b] = [v.parts[drag.i - 1].at / beat + 1, (v.parts[drag.i + 1]?.at ?? v.secs) / beat - 1];
      if (Math.abs(x - drag.x) > 3 || drag.to !== drag.was) drag = { ...drag, to: Math.max(a, Math.min(snap(S(x)), b)) };
    }
    else onseek(Math.max(0, Math.min(S(x), v.secs)));
  }
  function up() {
    const d = drag;
    drag = null;
    if (d?.kind === 'part' && Math.abs(d.to - d.was) > 1e-3) onparts(v.parts.map((p, i) => (i === d.i ? { ...p, at: d.to * beat } : p)));
    if (d?.kind === 'range') onrange(d.a === d.b ? null : [Math.min(d.a, d.b) / beat, Math.max(d.a, d.b) / beat]);
    if (d?.kind === 'page' && d.to !== null && Math.abs(d.to - now.pages[d.i]) > 1e-3) send(put(d.i, d.to, d.one));
  }
  function dbl(e) {
    const [x, y] = at(e);
    if (TAGS && y >= h - TAGS) return onopen();
    const to = snap(S(x));
    if (y < RULER || to < 1 || to > end - 1) return;
    // 있던 지점 위면 그대로 '첫 박'으로 굳힘
    const i = now.pages.findIndex((p) => Math.abs(p - to) < 0.5);
    send(put(i > 0 ? i : -1, to, e.shiftKey));
  }
  function menu(e) {
    e.preventDefault();
    const [x, y] = at(e);
    const i = y < h - TAGS ? near(x) : -1;
    if (i > 0) send(remove(now, i));
  }
  function wheel(e) {
    e.preventDefault();
    if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      from = Math.max(0, Math.min(start + ((e.deltaX || e.deltaY) / w) * span, v.secs - span));
      return;
    }
    const x = at(e)[0];
    const s = S(x);
    const next = Math.max(bar * 2, Math.min(span * (e.deltaY > 0 ? 1.25 : 0.8), v.secs));
    from = Math.max(0, s - (x / w) * next);
    len = next >= v.secs * 0.999 ? 0 : next;
  }
</script>

<div class="tl">
  <div class="cv" bind:clientWidth={w} bind:clientHeight={h}>
    <canvas
      bind:this={canvas}
      style="cursor:{hover > 0 || edge || drag?.kind === 'page' || drag?.kind === 'part' ? 'ew-resize' : 'default'}"
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={() => (drag = null)}
      onpointerleave={() => { hover = -1; edge = false; }}
      ondblclick={dbl}
      oncontextmenu={menu}
      onwheel={wheel}
    ></canvas>
  </div>
  <div class="bar muted">
    <button title="1" onclick={markHere}>{tr('firstHere')} <kbd>1</kbd></button>
    <button class={{ warn: v.auto_start && !v.found.sure && v.start }} title={tr('startWhy')} onclick={onstart}>{tr('startShort', tr(bars4 % 1 ? 'startAt' : 'startBar', Math.floor(bars4) + 1, Math.floor((bars4 - Math.floor(bars4)) * 4 + 1e-6) + 1))}</button>
    <span class="lab">{tr('setPage')}</span>
    <div class="seg">{#each [4, 8, 16] as n}<button class={{ on: v.settings.bars === n }} onclick={() => onbars(n)}>{tr('bars', n)}</button>{/each}</div>
    {#if v.weak_pages}<span class="warn">{tr('pagesWeak')}</span>{:else}<span class="hint" title={tr('pagesHint') + '. ' + tr('rangeHint')}>{tr('pagesHint')}. {tr('rangeHint')}</span>{/if}
    <span class="sp"></span>
    {#if len}<button class="ghost" onclick={() => (len = 0)}>{tr('wide')}</button>{/if}
    {#if v.range}<button class="ghost" onclick={() => onrange(null)}>{tr('rangeClear')}</button>{/if}
    {#if !v.auto_pages}<button class="ghost" onclick={() => onpages([], [], [])}>{tr('pagesAuto')}</button>{/if}
  </div>
</div>

<style>
  .tl { height: 100%; display: flex; flex-direction: column; background: var(--panel); border-top: 1px solid var(--line); }
  .cv { flex: 1; min-height: 0; position: relative; }
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; touch-action: none; }
  .bar { display: flex; align-items: center; gap: 6px; padding: 2px 12px; height: 32px; font-size: 12px; }
  .bar button { padding: 2px 8px; }
  .lab { margin-left: 8px; flex: none; }
  .seg { flex: none; margin-right: 8px; }
  kbd { font: inherit; font-size: 10px; padding: 0 4px; margin-left: 3px; border: 1px solid var(--line); border-radius: 3px; color: var(--muted); }
  .sp { flex: 1; }
  .hint { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .warn { color: var(--warn); }
  .bar button { flex: none; }
</style>

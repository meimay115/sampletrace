<script>
  import { invoke } from '@tauri-apps/api/core';
  import { t as tr, mmssd } from './i18n.svelte.js';
  import Label from './Label.svelte';
  // here: 지금 곡에서 울리는 원본 위치 (초). 울리지 않으면 null
  let { r, here = null, version, onlisten, onlabel, oncuts } = $props();
  let canvas = $state();
  let w = $state(600);
  let src = $state(null);
  let timer = 0;
  const H = 74;

  $effect(() => {
    void version;
    invoke('source_wave', { key: r.key, n: 2000 }).then((x) => (src = x), () => (src = null));
  });
  const tone = ['#ef6a4c', '#5aa9e6', '#f2c14e', '#7fd19b', '#c58bf2'];
  const cuts = $derived([...r.label_cuts].sort((a, b) => a[0] - b[0]));
  const parts = $derived.by(() => {
    if (!src) return [];
    const p = [[0, r.label], ...cuts];
    const names = [...new Set(p.map((x) => x[1]))];
    return p.map(([a, l], i) => ({ a, b: p[i + 1]?.[0] ?? src.secs, l, c: tone[names.indexOf(l) % tone.length] }));
  });

  $effect(() => {
    if (!canvas || !src) return;
    const k = window.devicePixelRatio || 1;
    canvas.width = Math.round(w * k);
    canvas.height = H * k;
    const g = canvas.getContext('2d');
    g.scale(k, k);
    g.fillStyle = '#101113';
    g.fillRect(0, 0, w, H);
    const X = (s) => (s / src.secs) * w;
    g.fillStyle = '#ffffff1c';
    for (const [a, b] of src.used) g.fillRect(X(a), 0, Math.max(1, X(b) - X(a)), H);
    const n = src.wave.length;
    for (let x = 0; x < w; x++) {
      const i = Math.floor((x / w) * n);
      const e = Math.max(i + 1, Math.floor(((x + 1) / w) * n));
      let m = 0;
      for (let j = i; j < e && j < n; j++) m = Math.max(m, src.wave[j]);
      const s = (x / w) * src.secs;
      g.fillStyle = parts.find((p) => s >= p.a && s < p.b)?.c ?? tone[0];
      const y = Math.max(0.5, m * (H / 2 - 12));
      g.fillRect(x, H / 2 + 6 - y, 1, y * 2);
    }
    g.font = '600 11px system-ui';
    for (const p of parts) {
      g.fillStyle = p.c;
      if (p.a > 0) g.fillRect(X(p.a), 0, 1, H);
      g.fillText(p.l, X(p.a) + 4, 11);
    }
  });
  const sec = (e) => (e.offsetX / canvas.clientWidth) * src.secs;
  // 두 번 누르는 것과 겹치지 않게 조금 기다렸다가 들려줌
  function click(e) {
    const s = sec(e);
    clearTimeout(timer);
    timer = setTimeout(() => onlisten(s), 260);
  }
  function dbl(e) {
    clearTimeout(timer);
    split(sec(e));
  }
  /** 지금 울리는 곳에서, 아니면 가장 긴 구간의 가운데에서 나눔 */
  function add() {
    const p = parts.reduce((a, b) => (b.b - b.a > a.b - a.a ? b : a));
    split(here > 0.1 && !cuts.some((c) => Math.abs(c[0] - here) < 0.2) ? here : (p.a + p.b) / 2);
  }
  function split(at) {
    const s = Math.round(at * 20) / 20;
    const before = parts.filter((p) => p.a <= s).at(-1)?.l;
    oncuts([...cuts, [s, before === 'VOCALS' ? 'INST.' : 'VOCALS']].sort((a, b) => a[0] - b[0]));
  }
  const change = (i, at, l) => oncuts(cuts.map((c, k) => (k === i ? [at ?? c[0], l ?? c[1]] : c)));
  const stop = (e) => {
    if (e.key === 'Enter') e.target.blur();
    e.stopPropagation();
  };
</script>

<div bind:clientWidth={w}>
  <canvas bind:this={canvas} style="height:{H}px" onclick={click} ondblclick={dbl}></canvas>
</div>
<div class="muted hint">{tr('splitHint')}</div>
{#if src}
  <div class="cuts">
    <span class="cut"><span class="at">{tr('labelFrom')}</span><span class="lb"><Label value={r.label} onset={onlabel} /></span></span>
    {#each cuts as c, i}
      <span class="cut">
        <input class="num at" value={mmssd(c[0])} onkeydown={stop}
          onchange={(e) => { const m = e.target.value.split(':').map(Number); const s = m.length > 1 ? m[0] * 60 + m[1] : m[0]; if (s >= 0) change(i, s, null); else e.target.value = mmssd(c[0]); }} />
        <span class="lb"><Label value={c[1]} onset={(x) => change(i, null, x)} /></span>
        <button class="ghost" title={tr('remove')} onclick={() => oncuts(cuts.filter((_, k) => k !== i))}>✕</button>
      </span>
    {/each}
    <button onclick={add}>{tr('labelAdd')}</button>
  </div>
{/if}

<style>
  canvas { width: 100%; display: block; border-radius: 6px; cursor: crosshair; }
  .hint { font-size: 12px; margin-top: 5px; }
  .cuts { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }
  .cut { display: flex; align-items: center; background: var(--panel-2); border-radius: 6px; padding: 2px 4px; gap: 4px; }
  .at { width: 64px; text-align: right; }
  .lb { width: 104px; display: flex; }
  .lb :global(input), .lb :global(select) { width: 100%; }
</style>

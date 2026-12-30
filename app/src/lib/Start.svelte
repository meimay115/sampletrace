<script>
  // 완성곡의 맨 앞이 플레이리스트의 어디인지
  import { t as tr } from './i18n.svelte.js';
  let { v, onstart, onclose } = $props();
  const beat = $derived(60 / v.bpm);
  /** 박 → [마디, 박, ms] */
  const split = (s) => {
    const whole = Math.floor(s + 1e-6);
    return [Math.floor(whole / 4) + 1, (((whole % 4) + 4) % 4) + 1, Math.max(0, Math.round((s - whole) * beat * 1000))];
  };
  const [bar, sub, ms] = $derived(split(v.start));
  const name = (s) => {
    const [a, b, c] = split(s);
    return tr(b > 1 || c ? 'startAt' : 'startBar', a, b);
  };
  const others = $derived([...(v.auto_start ? [] : [v.found.beat]), ...v.found.others].filter((b) => Math.abs(b - v.start) > 0.01));
  function put(e, i) {
    const n = parseInt(e.target.value, 10);
    const now = [bar, sub, ms];
    if (!Number.isFinite(n)) return (e.target.value = now[i]);
    now[i] = n;
    // 마디나 박을 새로 적으면 그 박에 딱 맞춤
    if (i < 2) now[2] = 0;
    if (i === 0) now[1] = 1;
    onstart((now[0] - 1) * 4 + now[1] - 1 + now[2] / 1000 / beat);
  }
  const enter = (e) => {
    e.stopPropagation();
    if (e.key === 'Enter') e.target.blur();
  };
</script>

<aside>
  <div class="top"><b>{tr('start')}</b><button class="ghost" title={tr('close')} onclick={onclose}>✕</button></div>
  <p class="muted">{tr('startWhy')}</p>
  <div class="at">
    <label><input class="num" type="number" step="1" value={bar} onkeydown={enter} onchange={(e) => put(e, 0)} /> {tr('startBarName')}</label>
    <label><input class="num" type="number" step="1" min="1" max="4" value={sub} onkeydown={enter} onchange={(e) => put(e, 1)} /> {tr('startBeatName')}</label>
    <label><input class="num" type="number" step="10" value={ms} onkeydown={enter} onchange={(e) => put(e, 2)} /> ms</label>
  </div>
  {#if v.auto_start}
    <p class={v.found.sure ? 'muted' : 'warn'}>{tr(v.found.sure ? 'startSure' : 'startUnsure')}</p>
  {:else}
    <p class="muted">{tr('startHand')}</p>
  {/if}
  {#if others.length}
    <section>
      <span class="muted">{tr('startOthers')}</span>
      <div class="list">{#each others as b}<button onclick={() => onstart(b)}>{name(b)}</button>{/each}</div>
    </section>
  {/if}
  {#if !v.auto_start}<button onclick={() => onstart(null)}>{tr('pagesAuto')}</button>{/if}
  <p class="muted">{tr('startMore')}</p>
</aside>

<style>
  aside { position: absolute; top: 0; right: 0; bottom: 0; width: 360px; max-width: 100%; z-index: 5; overflow: auto; padding: 10px 16px 18px; background: var(--panel-2); border-left: 1px solid var(--line); box-shadow: -10px 0 24px #0006; display: flex; flex-direction: column; gap: 12px; align-items: flex-start; }
  .top { width: 100%; display: flex; justify-content: space-between; align-items: center; font-size: 15px; }
  p { margin: 0; line-height: 1.5; }
  .at { display: flex; gap: 12px; }
  label { display: flex; align-items: center; gap: 5px; }
  input { width: 62px; }
  section { display: flex; flex-direction: column; gap: 5px; }
  .list { display: flex; flex-wrap: wrap; gap: 6px; }
</style>

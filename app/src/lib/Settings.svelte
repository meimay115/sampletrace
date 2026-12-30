<script>
  import { t as tr, lang, LANGS } from './i18n.svelte.js';
  let { v, small, onset, onkeep, onsmall, onlang, onclose } = $props();
  const s = $derived(v.settings);
  const set = (patch) => onset({ ...s, ...patch });
  const SIZES = [[1080, 1350], [1080, 1080], [1080, 1920], [1920, 1080]];
  const SHOW = [['show_pitch', 'pitch'], ['show_bpm', 'setBpm'], ['show_label', 'label'], ['show_covers', 'pic'], ['show_reverse', 'setReverse']];
  function short(e) {
    const n = parseFloat(e.target.value);
    if (n >= 0) set({ short: n });
    else e.target.value = s.short;
  }
</script>

<aside>
  <div class="top"><b>{tr('settings')}</b><button class="ghost" title={tr('close')} onclick={onclose}>✕</button></div>

  <section>
    <h3>{tr('setPage')}</h3>
    <div class="seg">{#each [4, 8, 16] as n}<button class={{ on: s.bars === n }} onclick={() => set({ bars: n })}>{tr('bars', n)}</button>{/each}</div>
  </section>
  <section>
    <h3>{tr('setSize')}</h3>
    <select value={SIZES.findIndex(([w, h]) => w === s.width && h === s.height)} onchange={(e) => { const [width, height] = SIZES[e.target.value]; set({ width, height }); }}>
      {#each SIZES as _, i}<option value={i}>{tr('size' + i)}</option>{/each}
    </select>
  </section>
  <section>
    <h3>{tr('setShow')}</h3>
    {#each SHOW as [k, name]}<label><input type="checkbox" checked={s[k]} onchange={(e) => set({ [k]: e.target.checked })} /> {tr(name)}</label>{/each}
  </section>
  <section>
    <h3>{tr('setStay')}</h3>
    <select value={s.stay} onchange={(e) => set({ stay: +e.target.value })}>
      {#each [...new Set([0, 1, 2, 4, 8, 16, s.stay])].sort((a, b) => a - b) as n}<option value={n}>{n ? tr('stayN', n) : tr('stay0')}</option>{/each}
    </select>
  </section>
  <section>
    <h3>{tr('setShort')}</h3>
    <span><input class="num" type="number" min="0" max="60" step="0.5" value={s.short} onchange={short} onkeydown={(e) => { e.stopPropagation(); if (e.key === 'Enter') e.target.blur(); }} /> {tr('sec')}</span>
  </section>
  <section>
    {#if v.settings_kept}<span class="muted">{tr('setKept')}</span>{:else}<button onclick={onkeep}>{tr('setKeep')}</button>{/if}
  </section>
  <hr />
  <section>
    <h3>{tr('setApp')}</h3>
    <label class="row">{tr('lang')} <select value={lang.now} onchange={(e) => onlang(e.target.value)}>{#each LANGS as [id, name]}<option value={id}>{name}</option>{/each}</select></label>
    <label><input type="checkbox" checked={small} onchange={(e) => onsmall(e.target.checked)} /> {tr('setSmall')}</label>
  </section>
</aside>

<style>
  aside { position: absolute; top: 0; right: 0; bottom: 0; width: 320px; max-width: 100%; z-index: 5; overflow: auto; padding: 10px 16px 18px; background: var(--panel-2); border-left: 1px solid var(--line); box-shadow: -10px 0 24px #0006; display: flex; flex-direction: column; gap: 14px; }
  .top { display: flex; justify-content: space-between; align-items: center; font-size: 15px; }
  section { display: flex; flex-direction: column; gap: 6px; align-items: flex-start; }
  h3 { margin: 0; font-size: 12px; font-weight: 600; color: var(--muted); }
  label { display: flex; align-items: center; gap: 7px; }
  select { min-width: 200px; }
  .row select { min-width: 120px; }
  input[type='number'] { width: 70px; }
  hr { width: 100%; margin: 0; border: 0; border-top: 1px solid var(--line); }
</style>

<script>
  // 합작 곡: 파트마다 위쪽 아티스트와 프로필 사진
  import { tick } from 'svelte';
  import { t as tr, mmss } from './i18n.svelte.js';
  import { nearBar } from './pages.js';
  let { v, t, over = null, onparts, onphoto, onbig, onseek, onclose } = $props();
  let box = $state();
  const beat = $derived(60 / v.bpm);
  const list = $derived(v.parts.map(({ at, artist, photo }) => ({ at, artist, photo })));
  const now = $derived(v.parts.findLastIndex((p) => p.at <= t + 1e-3));
  // 새 파트의 자리: 박에 딱 맞춰 둔 재생선은 그대로, 아니면 가까운 마디
  const spot = $derived.by(() => {
    const b = Math.max(0, Math.round((t - v.phase) / beat) * beat + v.phase);
    const s = Math.abs(b - t) < 0.006 ? b : nearBar(v.pages.map((p, i) => (i ? p : v.phase)), t, beat * 4);
    return Math.max(0, Math.min(s, v.secs - beat));
  });
  const there = $derived(v.parts.some((p) => Math.abs(p.at - spot) < beat / 2));

  async function add() {
    const at = spot;
    const next = [...list, { at, artist: '', photo: null }];
    // 앞에 아무것도 없으면 곡의 처음도 한 파트
    if (!list.length && at > 0) next.push({ at: 0, artist: '', photo: null });
    if (!(await onparts(next))) return;
    onseek(at);
    await tick();
    box?.querySelectorAll('input')[v.parts.findIndex((p) => Math.abs(p.at - at) < beat / 2)]?.focus();
  }
  function name(i, s) {
    const next = list.map((p) => ({ ...p }));
    next[i].artist = s;
    // 앞에 나온 아티스트면 사진도 함께
    next[i].photo ??= (s && list.find((p, j) => j !== i && p.artist === s && p.photo)?.photo) || null;
    onparts(next);
  }
  const drop = (i) => onparts(list.filter((_, j) => j !== i));
  const bare = (i) => onparts(list.map((p, j) => (j === i ? { ...p, photo: null } : p)));
  const first = (s) => [...(s || '').trim()][0]?.toUpperCase() ?? '';
</script>

<aside bind:this={box}>
  <div class="top"><b>{tr('parts')}</b><button class="ghost" title={tr('close')} onclick={onclose}>✕</button></div>
  <p class="muted">{tr('partsWhy')}</p>
  {#each v.parts as p, i (i)}
    <div class={['part', { now: i === now, over: over === i }]} data-part={i}>
      <button class="photo" title={p.thumb === '' ? tr('picLost') : p.photo ? tr('photoSwap') : tr('photoPick')} onclick={() => onphoto(i)}>
        {#if p.thumb}<img src={p.thumb} alt="" />{:else if p.photo}<span class="warn">!</span>{:else}{first(p.artist || v.artist) || '+'}{/if}
      </button>
      <div class="body">
        <input value={p.artist} placeholder={v.artist || tr('artist')} onkeydown={(e) => e.key === 'Enter' && e.target.blur()} onchange={(e) => name(i, e.target.value.trim())} />
        <div class="line">
          <button class="ghost num" title={tr('partGo')} onclick={() => onseek(p.at)}>{tr('splitFrom', mmss(p.at))}</button>
          <span class="sp"></span>
          {#if p.photo}<button class="ghost" onclick={() => bare(i)}>{tr('photoDrop')}</button>{:else}<button class="ghost" onclick={() => onphoto(i)}>{tr('photoPick')}</button>{/if}
          <button class="ghost" onclick={() => drop(i)}>{tr('remove')}</button>
        </div>
      </div>
    </div>
  {/each}
  {#if v.parts.some((p) => p.photo)}
    <div class="at">
      <span class="muted">{tr('photoAt')}</span>
      <div class="seg">{#each [false, true] as b}<button class={{ on: v.settings.big_photo === b }} onclick={() => onbig(b)}>{tr(b ? 'photoBig' : 'photoSmall')}</button>{/each}</div>
    </div>
  {/if}
  <button class="primary" disabled={there} onclick={add}>{tr('partAdd', mmss(spot))}</button>
  <p class="muted">{v.parts.length ? tr('partsMove') : tr('partsHow')}</p>
</aside>

<style>
  aside { position: absolute; top: 0; right: 0; bottom: 0; width: 360px; max-width: 100%; z-index: 5; overflow: auto; padding: 10px 16px 18px; background: var(--panel-2); border-left: 1px solid var(--line); box-shadow: -10px 0 24px #0006; display: flex; flex-direction: column; gap: 10px; }
  .top { display: flex; justify-content: space-between; align-items: center; font-size: 15px; }
  p { margin: 0; line-height: 1.5; }
  .part { display: flex; gap: 10px; align-items: center; padding: 8px; border: 1px solid var(--line); border-radius: 8px; background: var(--panel); }
  .part.now { border-color: var(--mark); }
  .part.over { border-color: var(--accent); }
  .photo { flex: none; width: 48px; height: 48px; padding: 0; border-radius: 50%; overflow: hidden; font-size: 18px; font-weight: 700; color: var(--muted); }
  .photo img { display: block; width: 100%; height: 100%; }
  .body { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .line { display: flex; align-items: center; font-size: 12px; }
  .line button { padding: 2px 6px; }
  .sp { flex: 1; }
  .at { display: flex; flex-direction: column; gap: 5px; align-items: flex-start; }
</style>

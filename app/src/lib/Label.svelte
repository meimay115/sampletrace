<script>
  // 라벨 고르기: 늘 네 가지가 다 보이고, 직접 쓸 수도 있음
  import { t as tr } from './i18n.svelte.js';
  let { value, onset, title = '' } = $props();
  const LABELS = ['INST.', 'VOCALS', 'FULL MIX', 'VOICE'];
  let writing = $state(false);
  const list = $derived(LABELS.includes(value) ? LABELS : [value, ...LABELS]);
  const focus = (el) => el.select();
  function pick(e) {
    if (e.target.value !== '\n') return onset(e.target.value);
    e.target.value = value;
    writing = true;
  }
  function done(e) {
    if (!writing) return;
    writing = false;
    const x = e.target.value.trim();
    if (x && x !== value) onset(x);
  }
  function key(e) {
    e.stopPropagation();
    if (e.key === 'Escape') writing = false;
    if (e.key === 'Enter' && !e.isComposing) e.target.blur();
  }
</script>

{#if writing}
  <input {title} {value} use:focus onblur={done} onkeydown={key} onclick={(e) => e.stopPropagation()} />
{:else}
  <select {title} {value} onchange={pick}>
    {#each list as l}<option value={l}>{l}</option>{/each}
    <option value={'\n'}>{tr('labelWrite')}</option>
  </select>
{/if}

<script>
  import { t as tr, mmss, mmssd } from './i18n.svelte.js';
  import Label from './Label.svelte';
  import SourceWave from './SourceWave.svelte';
  // onedits([[key, edit]...], order?), onhint(글)
  let { v, t = 0, sel = $bindable(null), listening = null, over = null, onedits, onapart, onlisten, onlink, onorder, onseek, onpic, onhint } = $props();
  let showShort = $state(false);
  let open = $state(null);

  // 짧은 원샷: 설정한 길이보다 짧고 꺼 둔 것
  const longest = (r) => Math.max(...r.spans.map(([a, b]) => b - a), 0);
  const short = (r) => !r.midi && !r.show && (r.length ?? longest(r)) < v.settings.short;
  const shorts = $derived(v.rows.filter(short).length);
  // 고르지 않은 피아노롤 패턴은 아래에 따로 모음
  const spare = (r) => r.midi && !r.show;
  const patterns = $derived(v.rows.filter((r) => r.midi).length);
  const rows = $derived.by(() => {
    const all = v.rows.filter((r) => showShort || !short(r));
    const rank = (r) => (!r.midi ? 0 : r.show ? 1 : 2);
    return [0, 1, 2].flatMap((k) => all.filter((r) => rank(r) === k));
  });

  const patched = (r, patch) => {
    const e = { ...r.edited, ...patch };
    for (const k of Object.keys(e)) if (e[k] === null || e[k] === undefined) delete e[k];
    return [r.key, e];
  };
  const set = (r, patch) => onedits([patched(r, patch)]);
  const text = (r, k, e) => set(r, { [k]: e.target.value.trim() || null });
  const pitchText = (c) => (c > 0 ? '+' : '') + +(c / 100).toFixed(2);
  function pitch(r, e) {
    const n = parseFloat(e.target.value.replace('−', '-'));
    set(r, { pitch: Number.isFinite(n) ? Math.round(n * 100) : null });
    e.target.value = pitchText(Number.isFinite(n) ? Math.round(n * 100) : r.pitch);
  }
  function bpm(r, e) {
    const n = parseFloat(e.target.value);
    set(r, { bpm: n > 0 ? n : null });
  }

  // ---------------- 보이는 방식 ----------------
  /** 이 줄과 함께 한 줄이 되는 것들. 첫째의 이름과 색이 쓰임 */
  const team = (r) => (r.group && r.show && !r.bottom && !r.voices ? v.rows.filter((x) => x.show && x.midi === r.midi && x.group === r.group && x.reversed === r.reversed && !x.bottom && !x.voices) : [r]);
  const lead = (r) => team(r)[0];
  const how = (r) => (r.voices ? 'v' : r.bottom ? 'b' : team(r).length > 1 ? 'g' : '');
  const others = (r) => v.rows.filter((x) => x.show && x.midi === r.midi && x !== r && x.reversed === r.reversed && !x.bottom && !x.voices && lead(x) === x && !team(r).includes(x));
  const why = (r) => {
    const h = how(r);
    if (r.midi) return h === 'g' && lead(r) !== r ? tr('midiJoinWhy', lead(r).title) : tr('midiOwnWhy');
    if (h === 'g') return lead(r) === r ? tr('howOwnWhy') : tr('howJoinWhy', lead(r).title);
    return tr({ v: 'howVoiceWhy', b: 'howBottomWhy', '': 'howOwnWhy' }[h]);
  };
  async function setHow(r, x) {
    if (x === 'g') return;
    const edits = [];
    let order;
    // 떠난 자리에 하나만 남으면 그것도 풀어 줌
    const left = team(r).filter((y) => y !== r);
    if (left.length === 1 && r.group) edits.push(patched(left[0], { group: null }));
    if (x.startsWith('j:')) {
      const to = v.rows.find((y) => y.key === x.slice(2));
      const mates = team(to);
      const id = mates.length > 1 ? to.group : Math.max(0, ...v.rows.map((y) => y.group ?? 0)) + 1;
      if (mates.length === 1) edits.push(patched(to, { group: id }));
      edits.push(patched(r, { group: id, voices: null, bottom: null, show: r.show ? r.edited.show ?? null : true }));
      // 합친 줄 바로 밑으로 옮김
      order = v.rows.map((y) => y.key).filter((k) => k !== r.key);
      order.splice(order.indexOf(mates.at(-1).key) + 1, 0, r.key);
    } else {
      edits.push(patched(r, { group: null, voices: x === 'v' || null, bottom: x === 'b' || null }));
    }
    if (!(await onedits(edits, order))) return;
    const now = v.rows.find((y) => y.key === r.key);
    if (!now) return;
    onhint(why(now));
    look(now);
  }
  /** 바뀐 모습이 바로 보이게 그 줄이 나오는 곳으로 */
  const look = (r) => r.show && !r.spans.some(([a, b]) => t >= a && t < b) && onseek(r.first + 0.3);
  async function check(r, on) {
    const alone = !on && r.midi && r.group ? team(r).filter((y) => y !== r) : [];
    const edits = [patched(r, { show: r.midi && !on ? null : on, ...(r.midi && !on ? { group: null } : {}) })];
    if (alone.length === 1) edits.push(patched(alone[0], { group: null }));
    if (!(await onedits(edits)) || !r.midi || !on) return;
    const now = v.rows.find((y) => y.key === r.key);
    if (now) {
      onhint(why(now));
      look(now);
    }
  }

  // ---------------- 같은 곡 합치기 ----------------
  const offer = $derived(v.offers[0]?.map((k) => v.rows.find((r) => r.key === k)).filter(Boolean));
  // 제목이 같으면 파일 이름으로 구별
  const offerNames = $derived(offer && (new Set(offer.map((r) => r.title)).size === offer.length ? offer.map((r) => r.title) : offer.map((r) => r.file)).join(', '));
  async function join() {
    const id = offer.find((r) => r.group)?.group ?? Math.max(0, ...v.rows.map((y) => y.group ?? 0)) + 1;
    const keys = offer.map((r) => r.key);
    // 떨어져 있으면 첫째 밑으로 모음
    const at = keys.map((k) => v.rows.findIndex((r) => r.key === k));
    let order;
    if (at.some((n, i) => n !== at[0] + i)) {
      order = v.rows.map((r) => r.key).filter((k) => !keys.includes(k));
      const before = v.rows.slice(0, at[0]).filter((r) => !keys.includes(r.key)).length;
      order.splice(before, 0, ...keys);
    }
    if (!(await onedits(offer.map((r) => patched(r, { group: id })), order))) return;
    const now = v.rows.find((r) => r.key === keys[0]);
    if (!now) return;
    sel = now.key;
    onhint(tr('howJoinWhy', now.title));
    look(now);
  }
  async function apart() {
    if (await onapart(offer.map((r) => r.key))) onhint(tr('offerNoted'));
  }

  function move(r, d) {
    const keys = rows.map((x) => x.key);
    const i = keys.indexOf(r.key);
    const j = i + d;
    // 샘플은 샘플끼리, 패턴은 패턴끼리 자리를 바꿈
    if (!rows[j] || rows[j].midi !== r.midi || spare(rows[j]) !== spare(r)) return;
    [keys[i], keys[j]] = [keys[j], keys[i]];
    onorder(keys);
  }
  const toggle = (r) => {
    sel = r.key;
    open = open === r.key ? null : r.key;
  };
  /** 지금 곡에서 울리는 원본 위치 */
  const here = (r) => {
    const c = r.spans.findLast(([a, b]) => t >= a && t < b);
    return c ? c[2] + ((t - c[0]) / (c[1] - c[0])) * (c[3] - c[2]) : null;
  };
  const enter = (e) => {
    if (e.key === 'Enter' && !e.isComposing) e.target.blur();
    if (e.key === 'Escape') {
      e.target.value = e.target.defaultValue;
      e.target.blur();
    }
    e.stopPropagation();
  };
  const ed = (r, k) => (r.edited[k] !== undefined ? 'ed' : '');
</script>

{#snippet shortBtn()}
  {#if shorts || showShort}
    <button class="ghost shorts" onclick={() => (showShort = !showShort)}>{showShort ? tr('hiddenOff') : tr('hidden', shorts)}</button>
  {/if}
{/snippet}

<div class="wrap">
  <div class="row head">
    <span title={tr('show')}></span><span></span><span></span><span>{tr('name')}</span><span>{tr('artist')}</span><span>{tr('label')}</span>
    <span class="r">{tr('pitch')}</span><span class="r">{tr('bpm')}</span><span>{tr('how')}</span><span class="r">{tr('first')}</span><span></span>
  </div>
  {#if offer?.length > 1}
    <div class="offer">
      <span>{tr('offer', offerNames)}</span>
      <button class="primary" onclick={join}>{tr('offerYes')}</button>
      <button onclick={apart}>{tr('offerNo')}</button>
    </div>
  {/if}
  {#each rows as r, n (r.key)}
    {@const joined = lead(r) !== r}
    {#if r.midi && !rows[n - 1]?.midi}{@render shortBtn()}<div class="section">{tr('midiHead', patterns)}</div>{/if}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class={['row', { sel: sel === r.key, off: !r.show, joined, over: over === r.key, asked: offer?.length > 1 && offer.includes(r) }]} data-key={r.key} onclick={() => (sel = r.key)}>
      <input type="checkbox" checked={r.show} title={tr('show')} onchange={(e) => check(r, e.target.checked)} />
      <input type="color" value={'#' + r.color} title={tr('color')} onchange={(e) => set(r, { color: e.target.value.slice(1).toUpperCase() })} />
      <button class={['pic', { none: !r.thumb, lost: r.thumb === '' }]} title={r.thumb === '' ? tr('picLost') : r.thumb ? tr('picSwap') : tr('picPick')} onclick={(e) => { e.stopPropagation(); sel = r.key; onpic(r); }}>
        {#if r.thumb}<img src={r.thumb} alt="" />{:else}{r.thumb === '' ? '!' : '+'}{/if}
      </button>
      <span class="cell">
        {#if joined}<span class="hook" title={tr('howJoinWhy', lead(r).title)}>↳</span>{/if}
        <input value={r.title} title={r.file} onkeydown={enter} onchange={(e) => text(r, 'title', e)} />
        {#if r.reversed}<b class="tag" title={tr('reversed')}>R</b>{/if}
      </span>
      <input value={r.artist} onkeydown={enter} onchange={(e) => text(r, 'artist', e)} />
      <span class="cell">
        <Label value={r.label} title={tr('label')} onset={(x) => set(r, { label: x })} />
        {#if !r.midi}<button class="ghost more-l" title={tr('labelMore')} onclick={(e) => { e.stopPropagation(); toggle(r); }}>{r.label_cuts.length ? '+' + r.label_cuts.length : '+'}</button>{/if}
      </span>
      {#if r.midi}
        <span></span><span></span>
      {:else}
        <input class="r num {ed(r, 'pitch')}" value={pitchText(r.pitch)} onkeydown={enter} onchange={(e) => pitch(r, e)} />
        <input class="r num {ed(r, 'bpm')}" value={r.bpm ? +r.bpm.toFixed(1) : ''} onkeydown={enter} onchange={(e) => bpm(r, e)} />
      {/if}
      <select class={how(r) ? 'ed' : ''} title={why(r)} value={how(r)} onchange={(e) => { const x = e.target.value; e.target.value = how(r); setHow(r, x); }}>
        {#if how(r) === 'g'}<option value="g">{joined ? tr('howJoined') : tr('howLead', team(r).length)}</option>{/if}
        <option value="">{tr(r.midi ? 'midiOwn' : 'howOwn')}</option>
        {#if !r.midi}
          <option value="b">{tr('howBottom')}</option>
          <option value="v">{tr('howVoice')}</option>
        {/if}
        {#if others(r).length}
          <optgroup label={tr(r.midi ? 'midiJoinHead' : 'howJoinHead')}>
            {#each others(r) as x (x.key)}<option value={'j:' + x.key}>{tr('howJoin', x.title)}</option>{/each}
          </optgroup>
        {/if}
      </select>
      <button class="ghost r num" onclick={(e) => { e.stopPropagation(); sel = r.key; onseek(r.first); }}>{mmss(r.first)}</button>
      <span class="btns">
        {#if r.midi}
          <!-- 들어 볼 파일이 없음 -->
        {:else if r.has_sound}
          <button class="ghost" title={tr('listen')} onclick={(e) => { e.stopPropagation(); onlisten(r.key, null); }}>{listening === r.key ? '■' : '▶'}</button>
        {:else}
          <button class="ghost warn" title={tr('noSound')} onclick={(e) => { e.stopPropagation(); onlink(r); }}>!</button>
        {/if}
        <button class="ghost" title={tr('more')} aria-expanded={open === r.key} onclick={(e) => { e.stopPropagation(); toggle(r); }}>{open === r.key ? '▴' : '▾'}</button>
      </span>
    </div>
    {#if open === r.key}
      <div class="more">
        <div class="line">
          <span class="muted file" title={r.midi ? r.file : r.path}>{tr(r.midi ? 'midiFrom' : 'file')}: {r.file}</span>
          <span class="muted">{tr('uses', r.clips, mmssd(r.secs))}</span>
          {#if r.muted}<span class="muted">{tr('mutedN', r.muted)}</span>{/if}
        </div>
        <div class="line">
          <button onclick={() => onpic(r)}>{tr(r.cover ? 'picSwap' : 'picPick')}</button>
          {#if r.cover}<button onclick={() => set(r, { cover: '' })}>{tr('picDrop')}</button>{/if}
          {#if !r.midi}<button onclick={() => onlink(r)}>{tr('linkFile')}</button>{/if}
          <button disabled={!Object.keys(r.edited).length} onclick={() => onedits([[r.key, {}]])}>{tr('auto')}</button>
          <span class="sp"></span>
          <button onclick={() => move(r, -1)}>{tr('up')}</button>
          <button onclick={() => move(r, 1)}>{tr('down')}</button>
        </div>
        <div class="line muted"><b>{tr('how')}</b> {why(r)}</div>
        {#if r.has_sound}
          <SourceWave {r} here={here(r)} version={v.wav} onlisten={(s) => onlisten(r.key, s)} onlabel={(x) => set(r, { label: x })} oncuts={(c) => set(r, { label_cuts: c.length ? c : null })} />
        {/if}
      </div>
    {/if}
  {/each}
  {#if !patterns}{@render shortBtn()}{/if}
</div>

<style>
  .wrap { height: 100%; overflow: auto; background: var(--panel); }
  .row {
    display: grid;
    grid-template-columns: 20px 28px 28px minmax(110px, 2fr) minmax(64px, 1.3fr) 118px 46px 54px 132px 42px 56px;
    gap: 6px;
    align-items: center;
    padding: 2px 10px;
    border-left: 3px solid transparent;
  }
  .row.sel { background: var(--panel-2); border-left-color: var(--accent); }
  .head > span { overflow: hidden; }
  .row.off > :not(:first-child) { opacity: 0.45; }
  .head { white-space: nowrap; position: sticky; top: 0; z-index: 2; background: var(--panel); color: var(--muted); font-size: 12px; border-bottom: 1px solid var(--line); padding-block: 7px; }
  .row :global(input:not([type='checkbox'], [type='color'])), .row :global(select) { width: 100%; border-color: transparent; background-color: transparent; }
  .row :global(input:hover), .row :global(select:hover), .row :global(input:focus) { border-color: var(--line); background-color: var(--bg); }
  .row input.ed, .row select.ed { color: #ffb39e; }
  .row.joined > :global(:nth-child(n + 2):nth-child(-n + 6)) { opacity: 0.5; }
  .row.over { outline: 2px solid var(--accent); outline-offset: -2px; }
  .pic { width: 28px; height: 28px; padding: 0; overflow: hidden; border-radius: 4px; }
  .pic.none { border-style: dashed; background: transparent; color: var(--muted); }
  .pic.lost { color: var(--warn); }
  .pic img { width: 100%; height: 100%; display: block; }
  .hook { color: var(--muted); padding: 0 2px 0 4px; }
  .more-l { padding: 2px 5px; color: var(--muted); }
  .r { text-align: right; }
  .cell { position: relative; display: flex; align-items: center; min-width: 0; }
  .tag { flex: none; font-size: 10px; padding: 0 4px; border-radius: 3px; background: var(--line); }
  .btns { display: flex; justify-content: flex-end; }
  .more { padding: 6px 12px 12px 16px; background: #1b1d20; border-block: 1px solid var(--line); }
  .line { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 8px; }
  .file { max-width: 340px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; -webkit-user-select: text; }
  .sp { flex: 1; }
  .offer { display: flex; align-items: center; gap: 8px; padding: 8px 12px; background: var(--panel-2); border-bottom: 1px solid var(--line); }
  .offer span { flex: 1; overflow-wrap: anywhere; }
  .offer button { flex: none; }
  .row.asked { box-shadow: inset 3px 0 var(--warn); }
  .section { padding: 12px 12px 6px 14px; color: var(--muted); font-size: 12px; border-top: 1px solid var(--line); margin-top: 8px; }
  .shorts { margin: 8px 12px 14px; color: var(--muted); }
</style>

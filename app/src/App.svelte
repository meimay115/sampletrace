<script>
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { open as pick, save as pickSave } from '@tauri-apps/plugin-dialog';
  import { t as tr, issue, lang, LANGS, mmss } from './lib/i18n.svelte.js';
  import { base as pageBase } from './lib/pages.js';
  import Preview from './lib/Preview.svelte';
  import Table from './lib/Table.svelte';
  import Parts from './lib/Parts.svelte';
  import Start from './lib/Start.svelte';
  import Settings from './lib/Settings.svelte';
  import Timeline from './lib/Timeline.svelte';

  let v = $state(null);
  let timeline = $state();
  let wave = $state([]);
  let start = $state(null);
  let slot = $state({ wav: null, zip: null });
  let t = $state(0);
  let playing = $state(false);
  let listening = $state(null);
  let sel = $state(null);
  let busy = $state(null);
  let note = $state(null);
  let showNotes = $state(false);
  let showSettings = $state(false);
  let showParts = $state(false);
  let showStart = $state(false);
  let overPart = $state(null);
  let small = $state(false);
  let overRow = $state(null);
  let showExport = $state(false);
  let part = $state(false);
  let exp = $state(null); // { done, all, secs } | { path, took }
  let ask = $state(null); // 저장할지 묻는 중이면 답을 받을 함수
  let askStop = $state(false); // 내보내는 중에 창을 닫으려 함
  let moved = $state(null);
  let over = $state(false);
  let noteTimer = 0;
  let bringing = $state(false); // 그림을 끌고 있는지

  const SOUND = ['wav', 'mp3', 'flac', 'ogg', 'wv', 'aiff', 'aif', 'm4a'];
  const PIC = ['png', 'jpg', 'jpeg', 'webp', 'bmp'];
  const ext = (p) => p.split('.').pop().toLowerCase();
  const base = (p) => p.split(/[\\/]/).pop();

  function say(text, bad = false) {
    note = { text, bad };
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => (note = null), bad || text.length > 40 ? 9000 : 3000);
  }

  // 같은 알림이 줄줄이 나오면 한 줄로 모음
  const MANY = ['sample_missing', 'sample_length_needed', 'sample_guess', 'audio_decode', 'image_lost', 'sample_twins'];
  const notes = $derived.by(() => {
    const out = [];
    for (const i of v?.issues ?? []) {
      const same = MANY.includes(i.code) && out.find((o) => o.code === i.code);
      if (same) same.names.push(i.args[0]);
      else out.push({ ...i, names: i.args ? [i.args[0]] : [] });
    }
    return out.map((o) => (o.names.length > 1 ? { ...o, args: [`${o.names.slice(0, 6).join(', ')}${o.names.length > 6 ? ` ... (${o.names.length})` : ''}`, ...(o.args ?? []).slice(1)] } : o));
  });

  // 고치는 일은 차례대로 하나씩 보냄
  let line = Promise.resolve();
  function call(cmd, args = {}) {
    const run = async () => {
      try {
        const r = await invoke(cmd, args);
        if (r?.rows) {
          v = r;
          if (sel && !r.rows.some((x) => x.key === sel)) sel = null;
        }
        return r ?? true;
      } catch (e) {
        say(issue(e), true);
        // 받아들여지지 않은 입력이 칸에 남지 않게 다시 그림
        if (v) v = { ...v };
        return null;
      }
    };
    const p = line.then(run);
    line = p;
    return p;
  }

  async function load(cmd, args) {
    if (busy) return;
    busy = tr('opening');
    playing = false;
    const r = await call(cmd, args);
    busy = null;
    if (!r?.rows) return;
    wave = await invoke('song_wave');
    t = Math.min(t, r.secs);
    if (cmd !== 'reload' && cmd !== 'link_file') {
      t = 0;
      sel = null;
      slot = { wav: null, zip: null };
      showNotes = r.issues.length > 0;
    }
    invoke('seek', { t });
  }

  async function openPath(path) {
    const p = await call('peek_project', { path });
    if (!p) return;
    const [wav, okWav, zip, okZip] = p;
    if (!(await guard())) return;
    if (okWav && okZip) return load('open_project', { path });
    moved = { path, wav: okWav ? wav : null, zip: okZip ? zip : null, lost: [!okWav && base(wav), !okZip && base(zip)].filter(Boolean) };
  }
  /** 지난번에 저장하지 못하고 꺼진 작업. 원본을 옮겼으면 어디 있는지 물음 */
  function resume() {
    const { wav, package: zip, has } = start.recovered;
    if (has[0] && has[1]) return load('recover', { wav: null, package: null });
    moved = { path: null, wav: has[0] ? wav : null, zip: has[1] ? zip : null, lost: [!has[0] && base(wav), !has[1] && base(zip)].filter(Boolean) };
  }
  async function findMoved() {
    const m = moved;
    if (!m.wav) m.wav = await pick({ filters: [{ name: tr('song'), extensions: SOUND }] });
    if (m.wav && !m.zip) m.zip = await pick({ filters: [{ name: 'zip', extensions: ['zip'] }] });
    if (m.wav && m.zip) {
      moved = null;
      const at = { wav: m.wav, package: m.zip };
      m.path ? load('open_moved', { path: m.path, ...at }) : load('recover', at);
    }
  }

  /** 저장하지 않은 것이 있으면 저장할지 물음. 이어서 해도 되면 true */
  async function guard() {
    if (!v?.dirty) return true;
    const k = await new Promise((f) => (ask = f));
    ask = null;
    return k === 'save' ? save() : k === 'no';
  }
  async function take(paths, row = null, part = null) {
    const proj = paths.find((p) => ext(p) === 'json');
    if (proj) return openPath(proj);
    const pic = paths.find((p) => PIC.includes(ext(p)));
    // 그림을 줄 위에 놓으면 그 샘플의 커버, 파트 위면 프로필 사진, 다른 데면 곡의 커버
    if (pic && v && part !== null) return photo(part, pic);
    if (pic && v) return row ? rowPic(row, pic) : cover(pic);
    if (paths.some((p) => ext(p) === 'flp')) return say(tr('flpOnly'), true);
    const wav = paths.find((p) => SOUND.includes(ext(p)));
    const zip = paths.find((p) => ext(p) === 'zip');
    if (!wav && !zip) return;
    if (wav) slot.wav = wav;
    if (zip) slot.zip = zip;
    if (slot.wav && slot.zip) {
      if (await guard()) load('new_song', { wav: slot.wav, package: slot.zip });
      else slot = { wav: null, zip: null };
    } else if (v) say(tr('needOther', slot.wav ? tr('zip') : tr('song')));
  }
  async function choose(kind) {
    const p = await pick({ filters: [kind === 'wav' ? { name: tr('song'), extensions: SOUND } : { name: 'zip', extensions: ['zip'] }] });
    if (p) take([p]);
  }
  async function chooseProject() {
    const p = await pick({ filters: [{ name: 'SampleTrace', extensions: ['json'] }] });
    if (p) openPath(p);
  }

  async function rowPic(r, path) {
    path ??= await pick({ title: r.title, filters: [{ name: tr('pic'), extensions: PIC }] });
    const kept = path && (await call('keep_cover', { path }));
    if (kept) call('set_edits', { edits: [[r.key, { ...r.edited, cover: kept }]], order: null });
  }
  const setParts = (parts) => call('set_parts', { parts: parts.map(({ at, artist, photo }) => ({ at, artist, photo })) });
  async function photo(i, path) {
    path ??= await pick({ title: v.parts[i].artist || v.artist, filters: [{ name: tr('photo'), extensions: PIC }] });
    const kept = path && (await call('keep_cover', { path }));
    if (kept) setParts(v.parts.map((p, j) => (j === i ? { ...p, photo: kept } : p)));
  }
  const setLang = (l) => {
    lang.set(l);
    invoke('set_lang', { lang: l });
  };
  const under = (p, s) => document.elementFromPoint(p.x / devicePixelRatio, p.y / devicePixelRatio)?.closest(s)?.dataset;

  const song = (patch) =>
    call('set_song', { song: { title: v.title, artist: v.artist, cover: v.cover, background: v.background, ...patch } });
  async function cover(p) {
    p ??= await pick({ filters: [{ name: tr('cover'), extensions: PIC }] });
    const kept = p && (await call('keep_image', { path: p }));
    if (kept) song({ cover: kept });
  }
  async function back(e) {
    const k = e.target.value;
    if (k === 'plain') return song({ background: 'plain' });
    const p = await pick({ filters: [{ name: tr('back'), extensions: PIC }] });
    const kept = p && (await call('keep_image', { path: p }));
    if (kept) await song({ background: { image: kept } });
    else v = { ...v };
  }

  async function save(as = false) {
    document.activeElement?.blur?.();
    let path = null;
    if (as || !v.file) {
      path = await pickSave({
        defaultPath: v.file ?? v.wav.replace(/\.[^.\\/]+$/, '') + '.sampletrace.json',
        filters: [{ name: 'SampleTrace', extensions: ['json'] }],
      });
      if (!path) return false;
    }
    const r = await call('save', { path });
    if (r) say(tr('saved'));
    return !!r;
  }

  // ---------------- 재생 ----------------
  async function toggle() {
    if (!v) return;
    if (playing) {
      playing = false;
      invoke('pause');
      return;
    }
    listening = null;
    await invoke('seek', { t });
    if (await call('play')) {
      playing = true;
      tick();
    }
  }
  async function tick() {
    while (playing || listening) {
      const s = await invoke('status');
      if (playing) {
        if (!s.song.playing) playing = false;
        t = Math.min(s.song.pos_ms / 1000, v.secs);
      }
      if (listening && !s.sample.playing) listening = null;
      await new Promise(requestAnimationFrame);
    }
  }
  function seek(s) {
    t = Math.max(0, Math.min(s, v.secs - 0.001));
    invoke('seek', { t });
  }
  async function hear(key, from) {
    if (listening === key && from === null) {
      listening = null;
      invoke('pause');
      return;
    }
    playing = false;
    listening = null;
    if (await call('listen', { key, from })) {
      listening = key;
      tick();
    }
  }
  async function link(r) {
    const p = await pick({ title: r.file, filters: [{ name: tr('file'), extensions: SOUND }] });
    if (p) load('link_file', { path: r.path, file: p });
  }

  // ---------------- 내보내기 ----------------
  const beat = $derived(v ? 60 / v.bpm : 1);
  // 재생선이 플레이리스트의 몇째 박인지. FL 의 눈금과 같은 숫자를 보임
  const flAt = $derived(v ? Math.floor(t / beat + v.start + 1e-6) : 0);
  const range = $derived(v?.range ? v.range.map((b) => b * beat) : null);
  const outSecs = $derived(part && range ? range[1] - range[0] : (v?.secs ?? 0));
  async function doExport() {
    // 앞서 만든 영상을 모르고 덮지 않게 아직 없는 이름으로
    const free = await invoke('free_path', { path: v.wav.replace(/\.[^.\\/]+$/, '') + '_sample_breakdown.mp4' });
    const path = await pickSave({
      defaultPath: free,
      filters: [{ name: 'mp4', extensions: ['mp4'] }],
    });
    if (!path) return;
    playing = false;
    invoke('pause');
    exp = { done: 0, all: 1, secs: 0 };
    const [from, to] = part && range ? range : [null, null];
    try {
      exp = await invoke('export', { path, from, to }); // { path, took }
    } catch (e) {
      exp = null;
      say(issue(e), e?.code !== 'export_cancelled');
    }
  }
  const closeExport = () => {
    showExport = false;
    exp = null;
  };
  const left = $derived(exp?.done > 0 && exp.all ? (exp.secs / exp.done) * (exp.all - exp.done) : 0);

  /** 창 닫기. 내보내는 중이면 그만둘지부터 물음 */
  async function quit(exporting) {
    if (exporting) {
      askStop = true;
      return;
    }
    askStop = false;
    if (!ask && (await guard())) invoke('close_now', { discard: true });
  }
  /** 첫 화면으로. 저장하지 않은 것이 있으면 먼저 물음 */
  async function fresh() {
    if (busy || (exp && !exp.path)) return;
    if (await guard()) leave();
  }
  async function leave() {
    playing = false;
    listening = null;
    await line;
    await invoke('close_song');
    v = null;
    wave = [];
    t = 0;
    sel = null;
    slot = { wav: null, zip: null };
    exp = note = moved = null;
    showExport = showSettings = showParts = showStart = showNotes = part = false;
    start = await invoke('start');
  }

  const isText = (el) => el.matches?.('input:not([type=checkbox]):not([type=color]):not([type=radio])');
  function key(e) {
    const c = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    // 화면 글자가 통째로 골라지거나 창이 새로 고쳐지지 않게
    if ((c && k === 'a' && !isText(e.target)) || k === 'f5' || (c && k === 'r')) e.preventDefault();
    if (!v || busy || ask || askStop) return;
    const typing = isText(e.target) || e.target.matches?.('select');
    if (c && k === 's') {
      e.preventDefault();
      save(e.shiftKey);
    } else if (c && k === 'n') {
      e.preventDefault();
      if (!showExport) fresh();
    } else if (showExport) {
      if (k === 'escape' && (!exp || exp.path)) closeExport();
    } else if (typing) return;
    else if (k === 'escape') showSettings = showParts = showStart = false;
    else if (c && k === 'z') {
      e.preventDefault();
      call('undo', { back: !e.shiftKey });
    } else if (c && k === 'y') {
      e.preventDefault();
      call('undo', { back: false });
    } else if (e.code === 'Space') {
      e.preventDefault();
      if (!e.repeat) toggle();
    } else if (k === 'arrowleft' || k === 'arrowright') {
      e.preventDefault();
      const g = beat * (e.shiftKey ? 4 : 1);
      // 마디는 그 구간의 첫 박부터 셈. 뒤로 갈 때 구간 처음이면 앞 구간의 마지막 마디로
      const back = k === 'arrowleft';
      const a = pageBase(v.pages.map((p, i) => (i ? p : v.phase)), back ? t - 0.01 : t + 0.01);
      const n = a + (back ? Math.ceil((t - a) / g - 0.01) - 1 : Math.floor((t - a) / g + 0.01) + 1) * g;
      seek(back ? n : Math.min(n, v.pages.find((p) => p > t + 0.01) ?? Infinity));
    } else if (e.key === '1' && !c) {
      timeline?.markHere();
    }
  }

  // 묻는 사이에 다 만들어졌으면 물음을 거둠
  $effect(() => {
    if (askStop && !(exp && !exp.path)) askStop = false;
  });
  $effect(() => {
    getCurrentWindow().setTitle(v ? `${v.dirty ? '● ' : ''}${v.title || tr('untitled')} - SampleTrace` : 'SampleTrace');
  });

  onMount(() => {
    const off = [
      listen('loading', (e) => (busy = tr('loading', ...e.payload))),
      listen('exporting', (e) => exp && !exp.path && (exp = { done: e.payload[0], all: e.payload[1], secs: e.payload[2] })),
      listen('ask-close', (e) => quit(e.payload)),
      getCurrentWebview().onDragDropEvent((e) => {
        const { type, paths, position } = e.payload;
        if (type === 'enter') bringing = paths.some((p) => PIC.includes(ext(p)));
        over = type === 'enter' || type === 'over';
        const at = (s) => (bringing && position ? under(position, s) : null);
        const key = at('[data-key]')?.key ?? null;
        const part = at('[data-part]')?.part ?? null;
        overRow = over ? key : null;
        overPart = over && part !== null ? +part : null;
        if (type === 'drop' && !busy && !showExport && !ask && !askStop) take(paths, v?.rows.find((r) => r.key === key), part === null ? null : +part);
      }),
    ];
    invoke('start').then((s) => {
      start = s;
      lang.set(s.config.lang);
      small = s.config.small;
    });
    return () => off.forEach((p) => p.then((f) => f()));
  });
  async function pickFfmpeg() {
    const p = await pick({});
    if (p && (await call('set_ffmpeg', { path: p }))) start = await invoke('start');
  }
</script>

<svelte:window onkeydown={key} oncontextmenu={(e) => isText(e.target) || e.preventDefault()} />

{#snippet langs()}
  <select title={tr('lang')} value={lang.now} onchange={(e) => setLang(e.target.value)}>
    {#each LANGS as [id, name]}<option value={id}>{name}</option>{/each}
  </select>
{/snippet}

{#if v}
  <div class="app">
    <header>
      <div class="song">
        <input class="big" value={v.title} placeholder={tr('title')} onkeydown={(e) => e.key === 'Enter' && e.target.blur()} onchange={(e) => song({ title: e.target.value.trim() })} />
        <input value={v.artist} placeholder={tr('artist')} onkeydown={(e) => e.key === 'Enter' && e.target.blur()} onchange={(e) => song({ artist: e.target.value.trim() })} />
        <button class={{ on: showParts }} title={tr('partsWhy')} onclick={() => { showParts = !showParts; showSettings = showStart = false; }}>{tr('parts')}{v.parts.length ? ` ${v.parts.length}` : ''}</button>
      </div>
      <span class="num bpm">{+v.bpm.toFixed(2)} BPM</span>
      <button onclick={() => (v.cover ? song({ cover: null }) : cover())}>{v.cover ? tr('coverDrop') : tr('coverPick')}</button>
      <select title={tr('back')} value={v.background === 'plain' ? 'plain' : 'image'} onchange={back}>
        <option value="plain">{tr('back')}: {tr('backPlain')}</option>
        <option value="image">{tr('back')}: {tr('backImage')}</option>
      </select>
      <span class="sp"></span>
      {#if notes.length || v.bad.length}
        <button class="ghost warn" onclick={() => (showNotes = !showNotes)}>{tr('notes', notes.length + (v.bad.length ? 1 : 0))}</button>
      {/if}
      <button class="ghost" disabled={!v.can_undo} title="{tr('undo')} (Ctrl+Z)" onclick={() => call('undo', { back: true })}>↶</button>
      <button class="ghost" disabled={!v.can_redo} title="{tr('redo')} (Ctrl+Y)" onclick={() => call('undo', { back: false })}>↷</button>
      <button title="Ctrl+N" onclick={fresh}>{tr('newSong')}</button>
      <button onclick={chooseProject}>{tr('openProject')}</button>
      <button class={{ on: showSettings }} onclick={() => { showSettings = !showSettings; showParts = showStart = false; }}>{tr('settings')}</button>
      <button onclick={() => load('reload', { wav: null, package: null })}>{tr('reload')}</button>
      <button onclick={() => save()}>{tr('save')}{v.dirty ? ' ●' : ''}</button>
      <button class="primary" onclick={() => { part = !!v.range; exp = null; showExport = true; }}>{tr('export')}</button>
    </header>
    {#if showNotes && (notes.length || v.bad.length)}
      <div class="notes">
        {#each notes as i}<div>{issue(i)}</div>{/each}
        {#if v.bad.length}<div>{tr('badFrames', v.bad.slice(0, 8).map(mmss).join(', '))}</div>{/if}
        <button class="ghost" onclick={() => (showNotes = false)}>{tr('close')}</button>
      </div>
    {/if}
    <main>
      <div class="left">
        <Table {v} {t} bind:sel {listening} over={overRow} onedits={(edits, order = null) => call('set_edits', { edits, order })} onlisten={hear} onlink={link} onorder={(order) => call('set_order', { order })} onapart={(keys) => call('keep_apart', { keys })} onseek={seek} onpic={rowPic} onhint={say} />
        {#if showStart}
          <Start {v} onstart={(beat) => call('set_start', { beat })} onclose={() => (showStart = false)} />
        {/if}
        {#if showParts}
          <Parts {v} {t} over={overPart} onparts={setParts} onphoto={photo} onbig={(big_photo) => call('set_settings', { settings: { ...v.settings, big_photo } })} onseek={seek} onclose={() => (showParts = false)} />
        {/if}
        {#if showSettings}
          <Settings {v} {small} onset={(settings) => call('set_settings', { settings })} onkeep={() => call('keep_settings')} onsmall={(x) => { small = x; invoke('set_small', { small: x }); }} onlang={setLang} onclose={() => (showSettings = false)} />
        {/if}
      </div>
      <div class="right">
        <div class="pv"><Preview {t} version={v.version} {playing} width={v.settings.width} height={v.settings.height} /></div>
        <div class="play">
          <button class="primary" onclick={toggle} title="Space">{playing ? tr('pause') : tr('play')}</button>
          <span class="num">{mmss(t)} / {mmss(v.secs)}</span>
          <span class="muted num">{Math.floor(flAt / 4) + 1}.{(((flAt % 4) + 4) % 4) + 1}</span>
        </div>
      </div>
    </main>
    <Timeline bind:this={timeline} {v} {wave} {t} sel={v.rows.find((r) => r.key === sel)} onseek={seek} onpages={(pages, marks, cuts) => call('set_pages', { pages, marks, cuts })} onbars={(bars) => call('set_settings', { settings: { ...v.settings, bars } })} onrange={(r) => call('set_range', { range: r })} onparts={setParts} onopen={() => { showParts = true; showSettings = showStart = false; }} onstart={() => { showStart = !showStart; showSettings = showParts = false; }} />
  </div>
{:else}
  <div class="hello">
    <div class="corner">{@render langs()}</div>
    <h1>SampleTrace</h1>
    {#if start && !start.ffmpeg}
      <div class="card warn">{issue({ code: 'ffmpeg_missing' })} <button onclick={pickFfmpeg}>{tr('ffmpegPick')}</button></div>
    {/if}
    {#if start?.recovered}
      <div class="card">
        <span>{tr('recovered', start.recovered.title)}</span>
        <button class="primary" onclick={resume}>{tr('resume')}</button>
        <button onclick={() => { invoke('drop_recovered'); start.recovered = null; }}>{tr('discard')}</button>
      </div>
    {/if}
    <div class={['drop', { over }]}>
      <p class="lead">{tr('drop')}</p>
      <p class="muted">{tr('dropSub')}</p>
      <div class="slots">
        <button class={{ primary: slot.wav }} onclick={() => choose('wav')}>{slot.wav ? base(slot.wav) : tr('pickWav')}</button>
        <button class={{ primary: slot.zip }} onclick={() => choose('zip')}>{slot.zip ? base(slot.zip) : tr('pickZip')}</button>
      </div>
    </div>
    <div class="recent">
      <button onclick={chooseProject}>{tr('openProject')}</button>
      {#each start?.config.recent ?? [] as p}<button class="ghost" title={p} onclick={() => openPath(p)}>{base(p).replace(/(\.sampletrace)?\.json$/, '')}</button>{/each}
    </div>
  </div>
{/if}

{#if busy}<div class="veil"><div class="box">{busy}</div></div>{/if}
{#if v && over && !bringing}<div class="veil"><div class="box">{tr('drop')}</div></div>{/if}
{#if moved}
  <div class="veil"><div class="box">
    <p>{tr('moved', moved.lost.join(', '))}</p>
    <div class="end"><button onclick={() => (moved = null)}>{tr('cancel')}</button><button class="primary" onclick={findMoved}>{tr('linkFile')}</button></div>
  </div></div>
{/if}
{#if showExport}
  <div class="veil"><div class="box">
    {#if exp?.path}
      <p>{tr('exported', mmss(exp.took))}</p>
      <p class="muted name">{base(exp.path)}</p>
      <div class="end"><button onclick={() => invoke('show_file', { path: exp.path })}>{tr('showFile')}</button><button class="primary" onclick={closeExport}>{tr('close')}</button></div>
    {:else if exp}
      <progress max={exp.all} value={exp.done}></progress>
      <p class="num">{tr('exporting', Math.floor((exp.done / exp.all) * 100), exp.done, exp.all, mmss(left))}</p>
      <div class="end"><button onclick={() => invoke('cancel_export')}>{tr('cancel')}</button></div>
    {:else}
      <label><input type="radio" bind:group={part} value={false} /> {tr('whole', mmss(v.secs))}</label>
      {#if range}<label><input type="radio" bind:group={part} value={true} /> {tr('part', mmss(range[0]), mmss(range[1]), mmss(range[1] - range[0]))}</label>
      {:else}<p class="muted">{tr('rangeHint')}</p>{/if}
      {#if outSecs > 140}<p class="warn">{tr('xLimit')}</p>{/if}
      <div class="end"><button onclick={() => (showExport = false)}>{tr('cancel')}</button><button class="primary" onclick={doExport}>{tr('export')}</button></div>
    {/if}
  </div></div>
{/if}
{#if askStop}
  <div class="veil"><div class="box">
    <p>{tr('askStop')}</p>
    <div class="end">
      <button onclick={() => (askStop = false)}>{tr('goOn')}</button>
      <button class="primary" onclick={() => quit(false)}>{tr('stopQuit')}</button>
    </div>
  </div></div>
{/if}
{#if ask}
  <div class="veil"><div class="box">
    <p>{tr('askSave')}</p>
    <div class="end">
      <button onclick={() => ask('')}>{tr('cancel')}</button>
      <button onclick={() => ask('no')}>{tr('dontSave')}</button>
      <button class="primary" onclick={() => ask('save')}>{tr('save')}</button>
    </div>
  </div></div>
{/if}
{#if note}<div class={['toast', { bad: note.bad }]} role="status">{note.text}</div>{/if}

<style>
  .app { height: 100%; display: grid; grid-template: auto auto minmax(0, 1fr) 176px / minmax(0, 1fr); }
  .app > :global(main) { grid-row: 3; }
  .app > :global(.tl) { grid-row: 4; }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 12px; background: var(--panel); border-bottom: 1px solid var(--line); }
  .song { display: flex; gap: 6px; }
  .song input { width: 150px; }
  .song .big { width: 230px; font-weight: 700; }
  .bpm { color: var(--muted); white-space: nowrap; }
  .sp { flex: 1; }
  .notes { grid-row: 2; padding: 8px 14px; background: #2b2718; color: #f0dcae; display: flex; flex-direction: column; gap: 3px; max-height: 150px; overflow: auto; border-bottom: 1px solid var(--line); }
  .notes button { align-self: flex-end; }
  main { display: grid; grid-template-columns: minmax(0, 1fr) clamp(300px, calc((100vh - 290px) * 0.8), 46vw); min-height: 0; }
  .left { position: relative; min-width: 0; min-height: 0; }
  header button.on { border-color: var(--accent); }
  .right { display: flex; flex-direction: column; min-height: 0; border-left: 1px solid var(--line); }
  .pv { flex: 1; min-height: 0; }
  .play { display: flex; align-items: center; gap: 12px; padding: 7px 12px; background: var(--panel); border-top: 1px solid var(--line); }
  .play button { min-width: 70px; }
  .hello { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 18px; padding: 24px; }
  .corner { position: absolute; top: 12px; right: 12px; }
  h1 { margin: 0; font-size: 30px; letter-spacing: -0.02em; }
  .card { display: flex; align-items: center; gap: 10px; padding: 10px 14px; border: 1px solid var(--line); border-radius: 8px; background: var(--panel); }
  .drop { width: min(680px, 90vw); padding: 46px 30px; border: 2px dashed var(--line); border-radius: 12px; text-align: center; }
  .drop.over { border-color: var(--accent); background: var(--panel); }
  .lead { font-size: 17px; margin: 0 0 6px; }
  .slots { display: flex; justify-content: center; gap: 10px; margin-top: 20px; }
  .slots button { max-width: 280px; overflow: hidden; text-overflow: ellipsis; padding: 8px 16px; }
  .recent { display: flex; flex-wrap: wrap; justify-content: center; gap: 6px; max-width: 680px; }
  .veil { position: fixed; inset: 0; background: #000a; display: flex; align-items: center; justify-content: center; z-index: 10; }
  .box { background: var(--panel-2); border: 1px solid var(--line); border-radius: 10px; padding: 20px 24px; min-width: 380px; max-width: 560px; display: flex; flex-direction: column; gap: 10px; }
  .box p { margin: 0; line-height: 1.5; }
  .name { overflow-wrap: anywhere; }
  .box label { display: flex; gap: 8px; align-items: center; }
  .box input[type='radio'] { accent-color: var(--accent); }
  .end { display: flex; justify-content: flex-end; gap: 8px; margin-top: 8px; }
  progress { width: 100%; accent-color: var(--accent); }
  .toast { position: fixed; left: 50%; bottom: 196px; transform: translateX(-50%); background: var(--panel-2); border: 1px solid var(--line); border-radius: 8px; padding: 9px 16px; z-index: 20; max-width: 70vw; pointer-events: none; }
  .toast.bad { border-color: var(--bad); }
</style>

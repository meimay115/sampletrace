<script>
  import { invoke } from '@tauri-apps/api/core';
  let { t = 0, version = 0, playing = false, width = 1080, height = 1350 } = $props();
  let canvas = $state();
  let busy = false;
  let last = '';

  // 앞 장을 다 받은 뒤에만 다음 장을 부탁함. 그사이 바뀐 것은 마지막 것만
  async function pull() {
    if (busy || !canvas) return;
    const want = `${Math.round(t * 30)}|${version}|${playing}`;
    if (want === last || !version) return;
    busy = true;
    last = want;
    try {
      const half = playing;
      const buf = await invoke('frame', { t, half });
      // 크기를 막 바꾼 참이면 받은 장이 옛 크기일 수 있음
      const [w, h] = half ? [width / 2, height / 2] : [width, height];
      if (buf.byteLength !== w * h * 4) return void (last = '');
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      canvas.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(buf), w, h), 0, 0);
    } catch {
      // 다시 여는 중이면 다음 장에서 다시
    } finally {
      busy = false;
    }
    pull();
  }
  $effect(() => {
    void t, version, playing;
    pull();
  });
</script>

<div class="box"><canvas bind:this={canvas} width="1080" height="1350" style="aspect-ratio:{width} / {height}"></canvas></div>

<style>
  .box { height: 100%; display: flex; align-items: center; justify-content: center; background: #101113; }
  canvas { max-height: 100%; max-width: 100%; display: block; }
  canvas { height: auto; width: auto; }
</style>

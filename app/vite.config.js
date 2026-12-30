import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Tauri 창에서만 열리므로 최신 크롬 기준으로 빌드합니다.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5181, strictPort: true },
  build: { target: 'chrome110', outDir: 'dist', emptyOutDir: true },
});

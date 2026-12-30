import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const appStateMock = decodeURIComponent(new URL('./error-toast-app-state-mock.ts', import.meta.url).pathname);

export default defineConfig({
  cacheDir: 'node_modules/.vite-error-toast-harness',
  envDir: false,
  publicDir: false,
  plugins: [svelte()],
  resolve: {
    alias: {
      '$app/state': appStateMock
    }
  },
  server: { host: '127.0.0.1', port: 19482, strictPort: true },
  optimizeDeps: { noDiscovery: true }
});

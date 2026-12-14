import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  envDir: false,
  publicDir: false,
  plugins: [svelte()],
  server: { host: '127.0.0.1', port: 19477, strictPort: true },
  optimizeDeps: { noDiscovery: true }
});

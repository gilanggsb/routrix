import type { ProxyOptions } from 'vite';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

const BACKEND_ORIGIN = 'http://127.0.0.1:20127';
const DEV_ALLOWED_ORIGINS = new Set(['http://127.0.0.1:5173', 'http://localhost:5173']);

type ProxyReqLike = {
  setHeader(name: string, value: string): void;
};

type IncomingReqLike = {
  headers: Record<string, string | string[] | undefined>;
};

type ProxyEmitterLike = {
  on(event: 'proxyReq', listener: (proxyReq: ProxyReqLike, req: IncomingReqLike) => void): void;
};

function backendProxy(): ProxyOptions {
  return {
    target: BACKEND_ORIGIN,
    changeOrigin: true,
    configure(proxy) {
      const emitter = proxy as unknown as ProxyEmitterLike;
      emitter.on('proxyReq', (proxyReq, req) => {
        const origin = req.headers.origin;
        if (typeof origin === 'string' && DEV_ALLOWED_ORIGINS.has(origin)) {
          proxyReq.setHeader('origin', BACKEND_ORIGIN);
        }
      });
    }
  };
}

export default defineConfig({
  plugins: [
    tailwindcss(),
    sveltekit({
      adapter: adapter({
        pages: 'build',
        assets: 'build',
        fallback: undefined,
        precompress: true,
        strict: true
      })
    })
  ],
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    proxy: {
      '^/api(/|$)': backendProxy(),
      '^/v1beta(/|$)': backendProxy(),
      '^/v1(/|$)': backendProxy(),
      '^/health$': backendProxy()
    }
  }
});

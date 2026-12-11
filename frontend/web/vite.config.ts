import type { ProxyOptions } from 'vite';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

const BACKEND_ORIGIN = 'http://127.0.0.1:20127';
const DEV_ALLOWED_ORIGINS = new Set(['http://127.0.0.1:5173', 'http://localhost:5173']);

function isPrivateOrLocalHostname(hostname: string): boolean {
  const lower = hostname.toLowerCase();
  if (lower === 'localhost' || lower.endsWith('.local')) return true;
  const parts = lower.split('.').map((part) => Number(part));
  if (parts.length !== 4 || parts.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) {
    return false;
  }
  const [a, b] = parts;
  if (a === 127 || a === 10) return true;
  if (a === 192 && b === 168) return true;
  if (a === 172 && b >= 16 && b <= 31) return true;
  // Carrier-grade NAT / Tailscale (100.64.0.0/10)
  if (a === 100 && b >= 64 && b <= 127) return true;
  return false;
}

function isAllowedDevOrigin(origin: string): boolean {
  if (DEV_ALLOWED_ORIGINS.has(origin)) return true;
  try {
    const parsed = new URL(origin);
    return parsed.protocol === 'http:' && parsed.port === '5173' && isPrivateOrLocalHostname(parsed.hostname);
  } catch {
    return false;
  }
}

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
        if (typeof origin === 'string' && isAllowedDevOrigin(origin)) {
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
    host: true,
    port: 5173,
    strictPort: true,
    allowedHosts: ['.local'],
    proxy: {
      '^/api(/|$)': backendProxy(),
      '^/v1beta(/|$)': backendProxy(),
      '^/v1(/|$)': backendProxy(),
      '^/health$': backendProxy()
    }
  }
});

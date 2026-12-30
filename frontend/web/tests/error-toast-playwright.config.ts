import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  testMatch: ['error-toast.spec.ts', 'success-toast.spec.ts'],
  workers: 1,
  retries: 0,
  reporter: 'line',
  use: {
    baseURL: 'http://127.0.0.1:19481',
    browserName: 'chromium',
    trace: 'off',
    screenshot: 'off',
    video: 'off'
  },
  webServer: [
    {
      command: 'node ./node_modules/vite/bin/vite.js --host 127.0.0.1 --port 19481 --strictPort --bypass-lock',
      cwd: '..',
      url: 'http://127.0.0.1:19481/dashboard',
      reuseExistingServer: false,
      timeout: 60_000,
      stderr: 'pipe'
    },
    {
      command: 'node ./node_modules/vite/bin/vite.js --config tests/error-toast-vite.config.ts --bypass-lock',
      cwd: '..',
      url: 'http://127.0.0.1:19482/tests/error-toast-harness.html',
      reuseExistingServer: false,
      timeout: 60_000,
      stderr: 'pipe'
    }
  ]
});

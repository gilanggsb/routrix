import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  testMatch: 'settings-revamp-ui.spec.ts',
  workers: 1,
  retries: 0,
  reporter: 'line',
  use: {
    baseURL: 'http://127.0.0.1:19483',
    browserName: 'chromium',
    trace: 'off',
    screenshot: 'off',
    video: 'off'
  },
  webServer: {
    command: 'node ./node_modules/vite/bin/vite.js --host 127.0.0.1 --port 19483 --strictPort --bypass-lock',
    cwd: '..',
    url: 'http://127.0.0.1:19483/dashboard',
    reuseExistingServer: false,
    timeout: 30000
  }
});

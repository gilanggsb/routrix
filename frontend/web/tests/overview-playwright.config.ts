import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  testMatch: 'overview-ui.spec.ts',
  workers: 1,
  retries: 0,
  reporter: 'line',
  use: { baseURL: 'http://127.0.0.1:19479', browserName: 'chromium', trace: 'off', screenshot: 'off', video: 'off' },
  webServer: {
    command: 'node ./node_modules/vite/bin/vite.js --host 127.0.0.1 --port 19479 --strictPort',
    cwd: '..',
    url: 'http://127.0.0.1:19479/dashboard',
    reuseExistingServer: false,
    timeout: 30000
  }
});

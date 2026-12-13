import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  testMatch: ['usage-ui.spec.ts', 'usage-details-behavior.ts'],
  workers: 1,
  retries: 0,
  reporter: 'line',
  use: { baseURL: 'http://127.0.0.1:19477', browserName: 'chromium' },
  webServer: {
    command: 'node ./node_modules/vite/bin/vite.js --config tests/usage-vite.config.ts',
    cwd: '..',
    url: 'http://127.0.0.1:19477/tests/usage-harness.html',
    reuseExistingServer: false,
    timeout: 30000
  }
});

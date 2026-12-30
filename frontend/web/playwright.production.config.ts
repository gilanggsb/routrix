import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  testMatch: 'production-auth.spec.ts',
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 90_000,
  reporter: [['./minimal-reporter.mjs']],
  preserveOutput: 'always',
  outputDir: process.env.ROUTRIX_PLAYWRIGHT_OUTPUT_DIR ?? (() => { throw new Error('owned output directory unavailable'); })(),
  use: {
    baseURL: `http://127.0.0.1:${process.env.ROUTRIX_E2E_PORT ?? '20127'}`,
    browserName: 'chromium',
    trace: 'off',
    screenshot: 'off',
    video: 'off'
  }
});

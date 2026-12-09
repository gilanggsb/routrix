import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  testMatch: 'failure-safety.spec.ts',
  workers: 1,
  retries: 0,
  reporter: [['./minimal-reporter.mjs']],
  preserveOutput: 'always',
  outputDir: process.env.ROUTRIX_PLAYWRIGHT_OUTPUT_DIR ?? (() => { throw new Error('owned output directory unavailable'); })(), 
  use: {
    browserName: 'chromium',
    trace: 'off',
    screenshot: 'off',
    video: 'off'
  }
});

import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: 'line',
  use: {
    baseURL: 'http://127.0.0.1:20127',
    browserName: 'chromium'
  },
  webServer: {
    command: 'cargo build --release --manifest-path ../../Cargo.toml && exec ../../target/release/server',
    cwd: '.',
    url: 'http://127.0.0.1:20127/health',
    reuseExistingServer: false,
    timeout: 120_000
  }
});

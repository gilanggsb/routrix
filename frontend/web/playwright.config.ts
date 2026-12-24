import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  testIgnore: [
    'production-auth.spec.ts',
    'failure-safety.spec.ts',
    'dashboard-management.spec.ts',
    'live-monitoring.spec.ts',
    'live-monitoring-series.spec.ts',
    'feature-logic.test.ts',
    'privacy-logic.test.ts',
    'usage-detail-logic.test.ts',
    'usage-ui.spec.ts',
    'live-usage-smoke.spec.ts',
    'monitoring-persistence.spec.ts',
    'error-toast.spec.ts'
  ],
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: 'line',
  use: {
    baseURL: 'http://127.0.0.1:20127',
    browserName: 'chromium'
  },
  webServer: {
    command: 'npm run build && cargo build --release --offline --locked --features server/e2e-fixture --manifest-path ../../Cargo.toml && exec ../../target/release/server',
    cwd: '.',
    url: 'http://127.0.0.1:20127/health',
    reuseExistingServer: false,
    timeout: 120_000
  }
});

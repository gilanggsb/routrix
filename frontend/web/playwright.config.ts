import { defineConfig } from '@playwright/test';

// @ts-ignore Node globals are supplied by the Playwright runner.
declare const process: { env: Record<string, string | undefined> };

const port = process.env.ROUTRIX_E2E_PORT ?? '20127';

export default defineConfig({
  testDir: './tests',
  testIgnore: [
    'production-auth.spec.ts',
    'failure-safety.spec.ts',
    'dashboard-management.spec.ts',
    'providers-env-headers.spec.ts',
    'live-monitoring.spec.ts',
    'live-monitoring-series.spec.ts',
    'feature-logic.test.ts',
    'privacy-logic.test.ts',
    'usage-detail-logic.test.ts',
    'usage-ui.spec.ts',
    'live-usage-smoke.spec.ts',
    'monitoring-persistence.spec.ts',
    'error-toast.spec.ts',
    'success-toast.spec.ts'
  ],
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: 'line',
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    browserName: 'chromium'
  },
  webServer: {
    command: `npm run build && cargo build --release --offline --locked --features server/e2e-fixture --manifest-path ../../Cargo.toml && ROUTRIX_BIND=127.0.0.1:${port} ROUTRIX_ORIGIN=http://127.0.0.1:${port} exec ../../target/release/server`,
    cwd: '.',
    url: `http://127.0.0.1:${port}/health`,
    reuseExistingServer: false,
    timeout: 120_000
  }
});

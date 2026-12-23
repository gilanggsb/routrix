import { expect, test } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only to read the owned runtime credential.
import { readFile } from 'node:fs/promises';

declare const process: { env: Record<string, string | undefined> };

const request = (id: number, model: string, provider: string) => ({
  id,
  model,
  provider,
  apiKeyLabel: `key-${id}`,
  clientHint: 'local-cli',
  stage: 'streaming',
  status: 'active',
  stages: [{ stage: 'received', elapsedMs: 0, deltaMs: 0 }],
  ttftMs: 200,
  responseBytes: 1024,
  responseChunks: 4,
  outputTokens: 20,
  tokensPerSecond: 10
});

const serverTimeMs = Date.UTC(2026, 0, 1, 12, 0);
const snapshot = {
  serverTimeMs,
  windowBuckets: [2, 2, 2, 2],
  modelBuckets: [
    { model: 'uc-deepseek-v4.1-flash', counts: [1, 1, 1, 1] },
    { model: 'other', counts: [1, 1, 1, 1] }
  ],
  activeRequests: [request(301, 'wz/uc-deepseek-v4.1-flash', 'WRUnce'), request(302, 'mystery/model-x', 'Other')],
  recentRequests: [],
  metrics: {
    activeRequests: 2,
    activeStreams: 2,
    medianTtftMs: 200,
    outputTokensPerSecond: 10,
    queueDepth: null,
    retries: 0,
    fallbacks: 0,
    providerHealth: 'ok',
    rateLimitPercent: null
  },
  health: {
    uptimeSeconds: 60,
    dbSizeBytes: 1024,
    rssBytes: 1024,
    activeConnections: null,
    sseConnections: 1,
    cpuPercent: 1,
    network: { received: 0, transmitted: 0 },
    history: [],
    processes: []
  }
};

test('pinned chart cards list only the requests that belong to each series', async ({ page }) => {
  const credentialPath = process.env.ROUTRIX_TEST_CREDENTIAL_PATH;
  if (credentialPath === undefined) throw new Error('owned runtime unavailable');
  const password = (await readFile(credentialPath, 'utf8')).trim();
  const pageErrors: string[] = [];
  page.on('pageerror', (error) => pageErrors.push(error.message));

  await page.goto('/dashboard/live-monitoring');
  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard\/chat$/);

  await page.addInitScript((initial) => {
    class FixtureEventSource {
      onmessage: ((event: MessageEvent) => void) | null = null;
      onerror: ((event: Event) => void) | null = null;
      constructor() {
        setTimeout(() => this.onmessage?.(new MessageEvent('message', { data: JSON.stringify(initial) })), 20);
      }
      close() {}
    }
    (window as unknown as { EventSource: typeof FixtureEventSource }).EventSource = FixtureEventSource;
  }, snapshot);

  await page.goto('/dashboard/live-monitoring');
  await expect(page.locator('.model-legend .legend-toggle')).toHaveCount(2);
  await page.locator('.chart-point').last().click();
  await expect(page.getByText('Pinned stream snapshot')).toBeVisible();

  const named = page.locator('.chart-model-card', { has: page.locator('strong', { hasText: /^uc-deepseek-v4\.1-flash$/ }) });
  const other = page.locator('.chart-model-card', { has: page.locator('strong', { hasText: /^other$/ }) });
  await expect(named.locator('.chart-req-item')).toHaveCount(1);
  await expect(named).toContainText('#301');
  await expect(other.locator('.chart-req-item')).toHaveCount(1);
  await expect(other).toContainText('#302');
  expect(pageErrors).toEqual([]);
});

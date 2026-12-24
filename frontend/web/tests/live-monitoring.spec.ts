import { expect, test } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only to read the owned runtime credential.
import { readFile } from 'node:fs/promises';

declare const process: { env: Record<string, string | undefined> };

const snapshot = (id: number, model: string, serverTimeMs: number, apiKeyLabel = 'fixture-key') => ({
  serverTimeMs,
  windowBuckets: [1, 2, 1, 3, 2, 2, 3, 4, 2, 1, 2, 3],
  modelBuckets: [
    { model: 'gpt-4o', counts: [1, 1, 0, 2, 1, 1, 2, 2, 1, 0, 1, 2] },
    { model: 'claude-3-5-sonnet', counts: [0, 1, 1, 1, 1, 1, 1, 2, 1, 1, 1, 1] }
  ],
  activeRequests: [{
    id,
    model,
    provider: 'fixture-provider',
    apiKeyLabel,
    clientHint: 'local-cli',
    requestHeaderBytes: 1024,
    requestBodyBytes: 24576,
    stage: 'streaming',
    status: 'active',
    stages: [
      { stage: 'received', elapsedMs: 0, deltaMs: 0 },
      { stage: 'routing', provider: 'fixture-provider', elapsedMs: 14, deltaMs: 14 },
      { stage: 'attempt', provider: 'fixture-provider', warning: { upstreamStatus: 429 }, elapsedMs: 180, deltaMs: 166 },
      { stage: 'streaming', provider: 'fixture-provider', elapsedMs: 240, deltaMs: 60 }
    ],
    contextBreakdown: {
      system: 1200,
      history: 4800,
      tools: 1600,
      results: 2400,
      input: 800,
      total: 10800,
      contextWindowMax: 128000
    },
    agentLoop: { level: 'warn', repeats: 2, note: 'Repeated tool pattern' },
    ttftMs: 240,
    responseBytes: 4096,
    responseChunks: 28,
    outputTokens: 320,
    tokensPerSecond: 64
  }],
  recentRequests: [],
  metrics: {
    activeRequests: 1,
    activeStreams: 1,
    medianTtftMs: 240,
    outputTokensPerSecond: 64,
    queueDepth: null,
    retries: 1,
    fallbacks: 0,
    providerHealth: 'warning',
    rateLimitPercent: null
  },
  health: {
    uptimeSeconds: 93784,
    dbSizeBytes: 204800,
    rssBytes: 67108864,
    activeConnections: null,
    sseConnections: 1,
    cpuPercent: 18.5,
    network: { received: 12288, transmitted: 24576 },
    history: [
      { timestampMs: serverTimeMs - 4000, cpuPercent: 12, rssBytes: 60000000, networkBytesPerSec: 18000 },
      { timestampMs: serverTimeMs - 2000, cpuPercent: 21, rssBytes: 64000000, networkBytesPerSec: 26000 },
      { timestampMs: serverTimeMs, cpuPercent: 18.5, rssBytes: 67108864, networkBytesPerSec: 36864 }
    ],
    processes: [
      { name: 'http-server', status: 'running' },
      { name: 'monitoring-collector', status: 'running' },
      { name: 'sqlite-db', status: 'running' }
    ]
  }
});

test('authenticated live monitoring matches mockup interactions and stays usable at mobile and desktop widths', async ({ page }) => {
  const credentialPath = process.env.ROUTRIX_TEST_CREDENTIAL_PATH;
  if (credentialPath === undefined) throw new Error('owned runtime unavailable');
  const password = (await readFile(credentialPath, 'utf8')).trim();
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const externalRequests: string[] = [];
  page.on('console', (message) => { if (message.type() === 'error') consoleErrors.push(message.text()); });
  page.on('pageerror', (error) => pageErrors.push(error.message));
  page.on('request', (request) => { if (new URL(request.url()).origin !== `http://127.0.0.1:${process.env.ROUTRIX_E2E_PORT ?? '20127'}`) externalRequests.push(request.url()); });

  await page.goto('/dashboard/live-monitoring');
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard\/chat$/);
  // The session check before sign-in answers 401, and the browser logs it.
  const signedOut = 'Failed to load resource: the server responded with a status of 401';
  expect(consoleErrors.filter((text) => !text.startsWith(signedOut))).toEqual([]);
  consoleErrors.length = 0;

  const first = snapshot(101, 'gpt-4o', Date.UTC(2026, 0, 1, 12, 0));
  const second = snapshot(202, 'claude-3-5-sonnet', Date.UTC(2026, 0, 1, 12, 1), 'fixture-key-b');
  await page.addInitScript(({ initial, later }) => {
    class FixtureEventSource {
      onmessage: ((event: MessageEvent) => void) | null = null;
      onerror: ((event: Event) => void) | null = null;
      constructor() {
        (window as unknown as { __monitoringSource?: FixtureEventSource }).__monitoringSource = this;
        setTimeout(() => this.onmessage?.(new MessageEvent('message', { data: JSON.stringify(initial) })), 20);
      }
      sendLater() {
        setTimeout(() => this.onmessage?.(new MessageEvent('message', { data: JSON.stringify(later) })), 80);
      }
      close() {}
    }
    (window as unknown as { EventSource: typeof FixtureEventSource; __sendMonitoringUpdate?: () => void }).EventSource = FixtureEventSource;
    (window as unknown as { __sendMonitoringUpdate?: () => void }).__sendMonitoringUpdate = () => {
      const source = (window as unknown as { __monitoringSource?: FixtureEventSource }).__monitoringSource;
      source?.sendLater();
    };
  }, { initial: first, later: second });

  await page.goto('/dashboard/live-monitoring');
  await expect(page.getByRole('heading', { name: 'Live monitoring' })).toHaveCount(1);
  await expect(page.getByRole('heading', { name: 'Live monitoring', level: 1 })).toBeVisible();
  await expect(page.locator('.stream-status')).toContainText('connected');
  await expect(page.locator('.chart-card')).toBeVisible();
  await expect(page.locator('.stream-chart .stream-axis-text').first()).toBeVisible();
  await expect(page.locator('.model-legend .legend-toggle')).toHaveCount(2);

  // Legend toggle hides/shows a model series
  await page.locator('.model-legend .legend-toggle').first().click();
  await expect(page.locator('.model-legend .legend-toggle').first()).toHaveAttribute('aria-pressed', 'false');
  await page.locator('.model-legend .legend-toggle').first().click();
  await expect(page.locator('.model-legend .legend-toggle').first()).toHaveAttribute('aria-pressed', 'true');

  // Window toggle changes window label
  await page.getByRole('button', { name: '15m' }).click();
  await expect(page.getByText('15 MINUTE WINDOW')).toBeVisible();
  await page.getByRole('button', { name: '1m' }).click();
  await expect(page.getByText('60 SECOND WINDOW')).toBeVisible();

  // Hover floating tooltip & click-to-pin drawer
  const points = page.locator('.chart-point');
  await points.last().hover();
  await expect(page.locator('.chart-tooltip')).toBeVisible();
  const pinnedTooltip = await page.locator('.chart-tooltip').textContent();
  await points.last().click();
  await expect(page.getByText('Pinned stream snapshot')).toBeVisible();
  await points.first().hover();
  await expect(page.locator('.chart-tooltip')).toHaveText(pinnedTooltip ?? '');
  await page.locator('.chart-selection-detail').getByRole('button', { name: 'Clear' }).click();
  await expect(page.getByText('Pinned stream snapshot')).toHaveCount(0);

  await points.first().click();
  await page.locator('.chart-selection-detail').getByRole('button', { name: 'Inspect' }).first().click();
  await expect(page.getByRole('tab', { name: 'Live Inspector' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('heading', { name: 'Request #101' })).toBeVisible();
  await expect(page.locator('.trace-alert.warn')).toBeVisible();
  await expect(page.locator('svg.breakdown-bar')).toHaveCount(1);
  await expect(page.locator('svg.breakdown-bar .breakdown-seg')).toHaveCount(5);
  await expect(page.locator('.breakdown-rows li')).toHaveCount(5);

  const info = page.getByRole('button', { name: 'More information' }).first();
  await info.focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('.info-popover')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.info-popover')).toHaveCount(0);

  await expect(page.getByRole('button', { name: 'Pause updates' })).toHaveCount(0);

  const search = page.getByRole('searchbox', { name: 'Search requests' });
  await search.focus();
  await search.fill('claude-3-5-sonnet');
  await expect.poll(() => search.evaluate((element) => document.activeElement === element)).toBe(true);
  await page.evaluate(() => (window as unknown as { __sendMonitoringUpdate: () => void }).__sendMonitoringUpdate());
  await expect.poll(() => search.evaluate((element) => document.activeElement === element)).toBe(true);
  await expect(page.locator('.inspector-row', { hasText: '#202' })).toBeVisible();
  await expect(search).toHaveValue('claude-3-5-sonnet');
  await expect(page.locator('.inspector-row', { hasText: '#101' })).toHaveCount(0);
  await search.fill('');
  await page.getByRole('combobox', { name: 'Key' }).selectOption('fixture-key-b');
  await expect(page.locator('.inspector-row', { hasText: '#202' })).toBeVisible();
  await page.getByRole('combobox', { name: 'Key' }).selectOption('');
  await page.locator('.inspector-row', { hasText: '#202' }).click();
  await expect(page.getByRole('heading', { name: 'Request #202' })).toBeVisible();

  await page.getByRole('tab', { name: 'System Health' }).click();
  await expect(page.getByRole('heading', { name: 'System Health' })).toBeVisible();
  await expect(page.locator('svg.sparkline')).toHaveCount(3);
  await expect(page.locator('.process-list li')).toHaveCount(3);
  await expect(page.getByText('sqlite-db')).toBeVisible();

  const shotDir = process.env.MONITORING_SCREENSHOT_DIR;
  for (const width of [1440, 375]) {
    await page.setViewportSize({ width, height: 900 });
    for (const [tabName, slug] of [['Overview', 'overview'], ['Live Inspector', 'inspector'], ['System Health', 'health']] as const) {
      await page.getByRole('tab', { name: tabName }).click();
      await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
      if (shotDir) {
        await page.screenshot({ path: `${shotDir}/${slug}-${width}.png`, fullPage: true });
      }
    }
  }

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
  expect(externalRequests).toEqual([]);
});

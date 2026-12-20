import { expect, test } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only to read the owned runtime credential.
import { readFile } from 'node:fs/promises';

declare const process: { env: Record<string, string | undefined> };

const snapshot = (id: number, model: string, serverTimeMs: number, apiKeyLabel = 'fixture-key') => ({
  serverTimeMs,
  windowBuckets: [1, 2, 1, 3],
  activeRequests: [{
    id, model, provider: 'fixture-provider', apiKeyLabel, clientHint: 'local fixture',
    stage: 'streaming', status: 'active', stages: [{ stage: 'routing', provider: 'fixture-provider' }],
    contextBreakdown: { system: 1, history: 2, tools: 0, results: 0, input: 3, total: 6, contextWindowMax: 128000 },
    agentLoop: { level: 'normal', repeats: 0, note: 'none' }, ttftMs: 12, responseBytes: 256,
    responseChunks: 2, outputTokens: 8, tokensPerSecond: 4
  }],
  recentRequests: [],
  metrics: { activeRequests: 1, activeStreams: 1, medianTtftMs: 12, outputTokensPerSecond: 4, queueDepth: 0, retries: 0, fallbacks: 0, providerHealth: 'healthy', rateLimitPercent: 2 },
  health: { uptimeSeconds: 123, dbSizeBytes: 2048, rssBytes: 4096, activeConnections: 1, sseConnections: 1, cpuPercent: 3, network: { received: 10, transmitted: 20 } }
});

test('authenticated live monitoring renders SSE updates and remains usable at mobile and desktop widths', async ({ page }) => {
  const credentialPath = process.env.ROUTRIX_TEST_CREDENTIAL_PATH;
  if (credentialPath === undefined) throw new Error('owned runtime unavailable');
  const password = await readFile(credentialPath, 'utf8');
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const externalRequests: string[] = [];
  page.on('console', (message) => { if (message.type() === 'error') consoleErrors.push(message.text()); });
  page.on('pageerror', (error) => pageErrors.push(error.message));
  page.on('request', (request) => { if (new URL(request.url()).origin !== 'http://127.0.0.1:20127') externalRequests.push(request.url()); });

  await page.goto('/dashboard/live-monitoring');
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard\/chat$/);

  const first = snapshot(101, 'fixture-model-a', Date.UTC(2026, 0, 1, 12, 0));
  const second = snapshot(202, 'fixture-model-b', Date.UTC(2026, 0, 1, 12, 1), 'fixture-key-b');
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
  await expect(page.getByRole('heading', { name: 'Live monitoring' })).toBeVisible();
  await expect(page.getByText('Connected')).toBeVisible();
  await expect(page.locator('.chart-card')).toBeVisible();
  await expect(page.locator('.stream-chart text')).not.toContainText('-');
  await expect(page.getByText('fixture-model-a')).toBeVisible();

  const points = page.locator('.chart-point');
  await points.last().hover();
  await expect(page.locator('.chart-tooltip')).toBeVisible();
  const pinnedTooltip = await page.locator('.chart-tooltip text').textContent();
  await points.last().click();
  await expect(page.getByText('Pinned stream snapshot')).toBeVisible();
  await points.first().hover();
  await expect(page.locator('.chart-tooltip text')).toHaveText(pinnedTooltip ?? '');
  await page.getByRole('button', { name: 'Clear' }).click();
  await expect(page.getByText('Pinned stream snapshot')).toHaveCount(0);
  await points.first().click();
  await page.getByRole('button', { name: 'Inspect' }).click();
  await expect(page.getByRole('tab', { name: 'Live Inspector' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('heading', { name: 'Request #101' })).toBeVisible();
  await page.getByRole('tab', { name: 'Overview' }).click();
  await points.first().click();
  await page.keyboard.press('Escape');
  await expect(page.getByText('Pinned stream snapshot')).toHaveCount(0);

  const info = page.getByRole('button', { name: 'More information' }).first();
  await info.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('status')).toContainText('Stepped lines show active streams');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('status')).toHaveCount(1);

  await page.getByRole('button', { name: 'Pause updates' }).click();
  await expect(page.getByRole('button', { name: 'Resume updates' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume updates' }).click();
  await expect(page.getByRole('button', { name: 'Pause updates' })).toBeVisible();

  await page.getByRole('tab', { name: 'Live Inspector' }).click();
  const search = page.getByRole('searchbox', { name: 'Search requests' });
  await search.focus();
  await search.fill('fixture-model-b');
  await expect.poll(() => search.evaluate((element) => document.activeElement === element)).toBe(true);
  await page.evaluate(() => (window as unknown as { __sendMonitoringUpdate: () => void }).__sendMonitoringUpdate());
  await expect.poll(() => search.evaluate((element) => document.activeElement === element)).toBe(true);
  await expect(page.getByRole('button', { name: /#202 fixture-model-b/ })).toBeVisible();
  await expect(search).toHaveValue('fixture-model-b');
  await expect(page.getByRole('button', { name: /#101 fixture-model-a/ })).toHaveCount(0);
  await search.fill('');
  await page.getByRole('combobox', { name: 'Key' }).selectOption('fixture-key-b');
  await expect(page.getByRole('button', { name: /#202 fixture-model-b/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /#101 fixture-model-a/ })).toHaveCount(0);
  await page.getByRole('combobox', { name: 'Key' }).selectOption('');
  await page.getByRole('button', { name: /#202 fixture-model-b/ }).click();
  await expect(page.getByRole('heading', { name: 'Request #202' })).toBeVisible();
  await expect(page.locator('.breakdown-row svg')).toHaveCount(5);
  const barWidths = await page.locator('.breakdown-row svg').evaluateAll((bars) => bars.map((bar) => bar.getBoundingClientRect().width));
  expect(new Set(barWidths).size).toBe(1);
  await page.getByRole('tab', { name: 'System Health' }).click();
  await expect(page.getByText('System health')).toBeVisible();

  for (const width of [375, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  }
  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
  expect(externalRequests).toEqual([]);
});

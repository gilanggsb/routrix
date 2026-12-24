import { test, chromium, expect } from '@playwright/test';
// @ts-ignore Node APIs are used only for the owned runtime credential.
import { readFile } from 'node:fs/promises';
// @ts-ignore Node globals are supplied by the Playwright runner.
declare const process: { env: Record<string, string | undefined> };
import { safePasswordSubmit } from './auth-test-helpers';

const origin = `http://127.0.0.1:${process.env.ROUTRIX_E2E_PORT ?? '20127'}`;

test('authenticated real dashboard reads isolated imported usage', async () => {
  const mark = (phase: string) => console.log(`ROUTRIX_SMOKE_PHASE:${phase}`);
  mark('connect');
  const endpoint = process.env.ROUTRIX_CDP_ENDPOINT;
  const credentialPath = process.env.ROUTRIX_TEST_CREDENTIAL_PATH;
  if (!endpoint || !credentialPath) throw new Error('owned runtime unavailable');
  const password = await readFile(credentialPath, 'utf8');
  const browser = await chromium.connectOverCDP(endpoint);
  const context = await browser.newContext({ baseURL: origin, serviceWorkers: 'block' });
  let externalRequests = 0;
  try {
    await context.route('**/*', async (route) => {
      if (new URL(route.request().url()).origin !== origin) {
        externalRequests++;
        await route.abort();
      } else {
        await route.continue();
      }
    });
    const page = await context.newPage();
    mark('unauth');
    const unauth = await page.request.get('/api/usage/stats');
    expect(unauth.status()).toBe(401);
    mark('login');
    await page.goto('/dashboard/login');
    await expect(page.getByRole('button', { name: 'Sign in' })).toBeEnabled();
    await safePasswordSubmit(page, password);
    await expect(page).toHaveURL(/\/dashboard\/chat$/);

    mark('csrf');
    const csrfResponse = await page.request.get('/api/auth/csrf');
    expect(csrfResponse.status()).toBe(200);
    const csrf = (await csrfResponse.json()).csrfToken;
    mark('export');
    const exportResponse = await page.request.get('/api/settings/database', {
      headers: {
        'x-routrix-reauth-password': password,
        'x-routrix-backup-passphrase': 'smoke test passphrase'
      }
    });
    expect(exportResponse.status()).toBe(200);
    // The export is an encrypted v2 envelope, so build a plain bundle (no secrets) for the import.
    const envelope = await exportResponse.json();
    expect(envelope.format).toBe('routrix-encrypted-export-v2');
    const bundle: Record<string, unknown> = {
      format: 'routrix-encrypted-export-v1',
      schemaVersion: envelope.schemaVersion,
      settings: {},
      providerConnections: [],
      providerNodes: [],
      proxyPools: [],
      apiKeys: [],
      combos: [],
      kv: []
    };
    const timestamp = '2025-01-02T12:00:00Z';
    bundle.usageHistory = [
      { timestamp, provider: 'alpha', model: 'model-a', promptTokens: 10, completionTokens: 5, cachedTokens: 4, cost: 0.25 },
      { timestamp, provider: 'beta', model: 'model-b', promptTokens: 20, completionTokens: 10, cachedTokens: 6, cost: 0.5 }
    ];
    bundle.usageDaily = [{ dateKey: '2025-01-02', data: { requests: 2, promptTokens: 30, completionTokens: 15, totalTokens: 45, cost: 0.75 } }];
    bundle.requestDetails = Array.from({ length: 101 }, (_, index) => ({
      id: `detail-${String(index).padStart(3, '0')}`, timestamp,
      provider: index === 0 ? 'beta' : 'alpha', model: index === 0 ? 'model-b' : 'model-a',
      status: index === 0 ? 500 : 200,
      data: { example: true, nested: { headers: { Authorization: 'sensitive-synthetic-marker' } } }
    }));
    mark('import');
    const imported = await page.request.post('/api/settings/database', {
      headers: { origin, 'sec-fetch-site': 'same-origin', 'x-csrf-token': csrf, 'x-routrix-reauth-password': password },
      data: bundle
    });
    expect(imported.status()).toBe(200);

    const get = async (path: string) => {
      const response = await page.request.get(path);
      expect(response.status()).toBe(200);
      return response.json();
    };
    mark('api');
    const stats = await get('/api/usage/stats');
    expect([stats.totalRequests, stats.totalPromptTokens, stats.totalCompletionTokens, stats.totalCachedTokens, stats.totalCost]).toEqual([2, 30, 15, 10, 0.75]);
    expect(stats.daily).toHaveLength(1);
    const history = await get('/api/usage/history?page=1&pageSize=1');
    expect(history.pagination).toEqual({ page: 1, pageSize: 1, total: 2, totalPages: 2 });
    expect(history.history).toHaveLength(1);
    const breakdown = await get('/api/usage/breakdown');
    expect(breakdown.providers.items).toHaveLength(2);
    expect(breakdown.models.items).toHaveLength(2);
    const options = await get('/api/usage/request-details/options');
    expect(options).toEqual({ providers: ['alpha', 'beta'], models: ['model-a', 'model-b'] });
    const filtered = await get('/api/usage/request-details?provider=beta&model=model-b&status=500&startDate=2025-01-02&endDate=2025-01-02&pageSize=1');
    expect(filtered.pagination.total).toBe(1);
    expect(filtered.details[0].id).toBe('detail-000');
    expect(JSON.stringify(filtered)).not.toContain('sensitive-synthetic-marker');
    const empty = await get('/api/usage/request-details?provider=beta&page=3&pageSize=1');
    expect(empty.details).toHaveLength(0);
    expect(empty.pagination).toEqual({ page: 3, pageSize: 1, total: 1, totalPages: 1 });

    mark('dashboard');
    await page.goto('/dashboard/usage');
    await expect(page.getByRole('heading', { name: 'Usage & Redacted Request Details' })).toBeVisible();
    await expect(page.getByLabel('Usage Totals')).toContainText('2');
    await expect(page.getByLabel('Usage Totals')).toContainText('10');
    await expect(page.getByLabel('Live Provider Topology')).toBeVisible();
    await expect(page.getByRole('region', { name: 'Recent Requests' })).toContainText('model-a');
    await expect(page.getByRole('region', { name: 'Top Usage Breakdown' })).toContainText('alpha');
    await page.getByRole('tab', { name: 'Details' }).click();
    await expect(page.getByRole('region', { name: 'Recent Usage History' })).toContainText('model-a');
    const panel = page.getByRole('region', { name: 'Sanitized Request Details' });
    await expect(panel.getByLabel('Provider')).toContainText('beta');
    await expect(panel.getByText('Page 1 of 2 · 101 total')).toBeVisible();
    await panel.getByRole('button', { name: 'Next' }).click();
    await expect(panel.getByText('Page 2 of 2 · 101 total')).toBeVisible();
    await panel.getByLabel('Provider').selectOption('beta');
    await expect(panel.getByText('Page 1 of 1 · 1 total')).toBeVisible();
    const row = panel.getByRole('row').filter({ hasText: 'detail-000' });
    await row.getByRole('button', { name: 'Inspect JSON' }).click();
    const detailModal = page.getByRole('dialog', { name: /Request Detail/ });
    await detailModal.getByRole('button', { name: /^Raw JSON/ }).click();
    await expect(detailModal.locator('.detail-json')).toContainText('[REDACTED]');
    await expect(detailModal.locator('.detail-json')).not.toContainText('sensitive-synthetic-marker');
    expect(externalRequests).toBe(0);
    mark('complete');
  } catch (error) {
    if (error instanceof Error && error.message.includes('Timed out waiting for response headers')) {
      console.log('ROUTRIX_SMOKE_FAILURE:response-headers-timeout');
    }
    throw error;
  } finally {
    await context.close();
    await browser.close();
  }
});

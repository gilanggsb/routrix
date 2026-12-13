import { expect, test, type Page, type Route } from '@playwright/test';
import { detailPanel, detailPath, installDetailFixture } from './usage-details-fixture';

const history = [{ id: 1, timestamp: '2026-01-01', endpoint: '/example', provider: 'provider', model: 'history-model', promptTokens: 3, completionTokens: 4, cost: 0.000001 }];
const details = [{ id: 'detail-one', timestamp: '2026-01-01', provider: 'provider', model: 'detail-model', status: 200, data: { example: true } }];
const pricing = { rates: { 'priced-model': { input: 1, output: 2 } }, overrides: {} };
const breakdown = {
  period: 'all', start: null, end: null, limit: 10,
  providers: { items: [{ id: 'provider-1', label: 'provider', missing: false, requests: 3, promptTokens: 30, completionTokens: 70, totalTokens: 100, cost: 0.01 }], truncated: false },
  models: { items: [{ id: null, label: 'history-model', missing: false, requests: 3, promptTokens: 30, completionTokens: 70, totalTokens: 100, cost: 0.01 }], truncated: false },
  accounts: { items: [], truncated: false },
  apiKeys: { items: [], truncated: false }
};
const stats = (daily: unknown[]) => ({ totalRequests: 3, totalPromptTokens: 30, totalCompletionTokens: 70, totalCost: 0.01, daily, history: [] });
const day = (dateKey: string, requests: number, totalTokens: number, cost: number) => ({ dateKey, data: { requests, totalTokens, cost } });

async function mockApi(page: Page, options: { daily?: unknown[]; failStats?: boolean; failBreakdown?: boolean; failDetails?: boolean; breakdownPayload?: unknown; breakdownWait?: Promise<void>; emptyHistory?: boolean; emptyDetails?: boolean; emptyOptions?: boolean; wait?: Promise<void> } = {}) {
  let calls = 0;
  await page.route('**/api/**', async (route: Route) => {
    calls++;
    if (options.wait) await options.wait;
    const path = new URL(route.request().url()).pathname;
    if (options.breakdownWait && path === '/api/usage/breakdown') await options.breakdownWait;
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': options.breakdownPayload ?? breakdown,
      '/api/usage/stats': stats(options.daily ?? []),
      '/api/usage/history': { history: options.emptyHistory ? [] : history, pagination: { page: 1, pageSize: 20, total: options.emptyHistory ? 0 : 1, totalPages: options.emptyHistory ? 0 : 1 } },
      '/api/usage/request-details': { details: options.emptyDetails ? [] : details, pagination: { page: 1, pageSize: 100, total: options.emptyDetails ? 0 : details.length, totalPages: options.emptyDetails ? 0 : 1 } },
      '/api/usage/request-details/options': options.emptyOptions ? { providers: [], models: [] } : { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    if (!(path in payloads)) throw new Error(`Unexpected API request: ${path}`);
    const failed = (path === '/api/usage/stats' && options.failStats) || (path === '/api/usage/breakdown' && options.failBreakdown) || (path === '/api/usage/request-details' && options.failDetails);
    await route.fulfill({ status: failed ? 503 : 200, json: failed ? { error: 'Unavailable' } : payloads[path] });
  });
  return () => calls;
}

const chart = (page: Page) => page.getByRole('region', { name: 'Daily Usage' });
const historyPanel = (page: Page) => page.getByRole('region', { name: 'Recent Usage History' });
const breakdownPanel = (page: Page) => page.getByRole('region', { name: 'Top Usage Breakdown' });

async function monitorProcessedResponses(page: Page) {
  await page.addInitScript(() => {
    const processed: string[] = [];
    (window as unknown as { usageProcessed: string[] }).usageProcessed = processed;
    const originalFetch = window.fetch;
    window.fetch = async (...args) => {
      const response = await originalFetch(...args);
      const json = response.json.bind(response);
      response.json = async () => {
        const result = await json();
        const url = new URL(response.url);
        setTimeout(() => processed.push(url.pathname + url.search), 0);
        return result;
      };
      return response;
    };
  });
}

async function expectProcessed(page: Page, path: string, count = 1) {
  await expect.poll(() => page.evaluate(({ path }) =>
    (window as unknown as { usageProcessed: string[] }).usageProcessed.filter((item) => item === path).length,
    { path }
  )).toBe(count);
}

test('loading, empty history and refresh use the seven-column table', async ({ page }) => {
  let release!: () => void;
  const wait = new Promise<void>((resolve) => { release = resolve; });
  const calls = await mockApi(page, { emptyHistory: true, wait });
  await page.goto('/tests/usage-harness.html');
  await expect(chart(page).getByText('Loading daily usage…')).toBeVisible();
  const cell = historyPanel(page).getByText('Loading usage history…');
  await expect(cell).toHaveAttribute('colspan', '7');
  await expect(historyPanel(page).getByRole('button', { name: 'Refresh' })).toBeDisabled();
  release();
  await expect(chart(page).getByText('No daily usage recorded yet.')).toBeVisible();
  await expect(historyPanel(page).getByText('No gateway requests recorded yet.')).toHaveAttribute('colspan', '7');
  await historyPanel(page).getByRole('button', { name: 'Refresh' }).click();
  await expect.poll(calls).toBe(12);
  await expect(historyPanel(page).getByText('No gateway requests recorded yet.')).toBeVisible();
});

test('breakdown renders each dimension, truncation and empty states without unexpected fields', async ({ page }) => {
  const item = (label: string, requests: number, totalTokens: number, cost: number) => ({
    id: label, label, missing: false, requests, promptTokens: 1, completionTokens: totalTokens - 1, totalTokens, cost,
    apiKey: 'synthetic-hidden-key', data: { token: 'synthetic-hidden-token' }
  });
  await mockApi(page, { breakdownPayload: {
    ...breakdown,
    providers: { items: [item('Provider A', 11, 1200, 0.12)], truncated: true },
    models: { items: [item('Model B', 22, 2300, 0.23)], truncated: false },
    accounts: { items: [item('Account C', 33, 3400, 0.34)], truncated: false },
    apiKeys: { items: [item('Key D', 44, 4500, 0.45)], truncated: false },
    secret: 'synthetic-hidden-secret'
  } });
  await page.goto('/tests/usage-harness.html');
  const panel = breakdownPanel(page);
  for (const [heading, label, requests, tokens, cost] of [
    ['Providers', 'Provider A', '11', '1,200', '$0.1200'],
    ['Models', 'Model B', '22', '2,300', '$0.2300'],
    ['Accounts', 'Account C', '33', '3,400', '$0.3400'],
    ['API Keys', 'Key D', '44', '4,500', '$0.4500']
  ]) {
    const section = panel.getByRole('region', { name: heading });
    const row = section.getByRole('row').filter({ hasText: label });
    await expect(row.getByRole('rowheader')).toHaveText(label);
    await expect(row.locator('td')).toHaveText([requests, tokens, cost]);
  }
  await expect(panel.getByRole('region', { name: 'Providers' }).getByText('Top 10')).toBeVisible();
  await expect(panel.getByText(/synthetic-hidden/)).toHaveCount(0);
});

test('empty breakdown dimensions have explicit empty states', async ({ page }) => {
  const empty = { items: [], truncated: false };
  await mockApi(page, { breakdownPayload: { ...breakdown, providers: empty, models: empty, accounts: empty, apiKeys: empty } });
  await page.goto('/tests/usage-harness.html');
  const panel = breakdownPanel(page);
  for (const text of ['No provider usage recorded.', 'No model usage recorded.', 'No account usage recorded.', 'No API key usage recorded.']) {
    await expect(panel.getByText(text)).toBeVisible();
  }
});

test('request detail filters send exact values and reset to page one', async ({ page }) => {
  const detailCalls: string[] = [];
  await page.route('**/api/**', async (route: Route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/api/usage/request-details') detailCalls.push(url.pathname + url.search);
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history, pagination: { page: 1, pageSize: 20, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: 2, totalPages: 2 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  const panel = page.getByRole('region', { name: 'Sanitized Request Details' });
  await panel.getByLabel('Provider').selectOption('provider');
  await panel.getByLabel('Model').selectOption('detail-model');
  await panel.getByLabel('Status (100–599)').fill('418');
  await panel.getByLabel('Start date (UTC)').fill('2026-01-01');
  await panel.getByLabel('End date (UTC)').fill('2026-01-31');
  await expect.poll(() => detailCalls.length).toBeGreaterThan(1);
  await expect.poll(() => detailCalls.at(-1)).toBe('/api/usage/request-details?provider=provider&model=detail-model&status=418&startDate=2026-01-01&endDate=2026-01-31&page=1&pageSize=100');
  await panel.getByRole('button', { name: 'Reset filters' }).click();
  await expect.poll(() => detailCalls.at(-1)).toBe('/api/usage/request-details?page=1&pageSize=100');
});

test('inspected JSON is cleared when request details change', async ({ page }) => {
  await installDetailFixture(page);
  await page.goto('/tests/usage-harness.html');
  const panel = detailPanel(page);
  const oldRow = panel.getByRole('row').filter({ hasText: 'alpha-page-1' });
  await oldRow.getByRole('button', { name: 'Inspect JSON' }).click();
  await expect(panel.locator('.detail-json')).toBeVisible();
  await panel.getByLabel('Provider').selectOption('beta');
  const replacementRow = panel.getByRole('row').filter({ hasText: 'beta-page-1' });
  await expect(replacementRow).toBeVisible();
  await expect(replacementRow.getByRole('button', { name: 'Inspect JSON' })).toBeVisible();
  await expect(panel.locator('.detail-json')).toHaveCount(0);
});

test('request detail options load independently and remain available to filters', async ({ page }) => {
  await mockApi(page);
  await page.goto('/tests/usage-harness.html');
  const panel = page.getByRole('region', { name: 'Sanitized Request Details' });
  await expect(panel.getByLabel('Provider')).toContainText('provider');
  await expect(panel.getByLabel('Model')).toContainText('detail-model');
});

test('request details empty state remains actionable', async ({ page }) => {
  await mockApi(page, { emptyDetails: true, emptyOptions: true });
  await page.goto('/tests/usage-harness.html');
  const panel = page.getByRole('region', { name: 'Sanitized Request Details' });
  await expect(panel.getByText('No provider or model options available.')).toBeVisible();
  await expect(panel.locator('.rx-muted').getByText('No request details match these filters.')).toBeVisible();
  await expect(panel.getByRole('button', { name: 'Refresh' })).toBeEnabled();
});

test('breakdown loading does not block other panels', async ({ page }) => {
  let release!: () => void;
  const delayed = new Promise<void>((resolve) => { release = resolve; });
  await mockApi(page, { breakdownWait: delayed });
  await page.goto('/tests/usage-harness.html');
  await expect(breakdownPanel(page).getByText('Loading usage breakdown…')).toBeVisible();
  await expect(page.getByLabel('Usage Totals')).toContainText('3');
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  await expect(page.getByText('priced-model')).toBeVisible();
  await expect(page.getByText('detail-one')).toBeVisible();
  await page.getByRole('button', { name: 'Inspect JSON' }).click();
  await expect(page.getByText('"example": true')).toBeVisible();
  release();
  await expect(breakdownPanel(page).getByRole('region', { name: 'Providers' })).toBeVisible();
});

test('request details failure is independent and retryable', async ({ page }) => {
  const calls = await mockApi(page, { failDetails: true });
  await page.goto('/tests/usage-harness.html');
  const panel = page.getByRole('region', { name: 'Sanitized Request Details' });
  await expect(panel.getByRole('alert')).toContainText('Request details');
  await expect(page.getByText('priced-model')).toBeVisible();
  await panel.getByRole('button', { name: 'Try again' }).click();
  await expect.poll(calls).toBe(7);
});

test('request detail options failure is explicit and retryable', async ({ page }) => {
  let attempts = 0;
  await page.route('**/api/**', async (route: Route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === '/api/usage/request-details/options') {
      attempts++;
      await route.fulfill({ status: 503, json: { error: 'Unavailable' } });
      return;
    }
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history, pagination: { page: 1, pageSize: 20, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[path] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(page.getByRole('alert')).toContainText('Request detail filters');
  await page.getByRole('button', { name: 'Retry filter options' }).click();
  await expect.poll(() => attempts).toBe(2);
});

test('breakdown failure leaves other panels available', async ({ page }) => {
  await mockApi(page, { failBreakdown: true });
  await page.goto('/tests/usage-harness.html');
  await expect(page.getByRole('region', { name: 'Top Usage Breakdown' }).getByText('Usage breakdown is unavailable.')).toBeVisible();
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  await expect(page.getByText('priced-model')).toBeVisible();
});

test('stats failure leaves history, pricing and details available', async ({ page }) => {
  await mockApi(page, { failStats: true });
  await page.goto('/tests/usage-harness.html');
  await expect(chart(page).getByText('Daily usage is unavailable.')).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Usage summary: Server is unavailable.');
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  await expect(page.getByText('priced-model')).toBeVisible();
  await expect(page.getByText('detail-one')).toBeVisible();
  await page.getByRole('button', { name: 'Inspect JSON' }).click();
  await expect(page.getByText('"example": true')).toBeVisible();
});

test('single zero day renders equivalent zero values and no positive bar', async ({ page }) => {
  await mockApi(page, { daily: [day('2026-01-01', 0, 0, 0)] });
  await page.goto('/tests/usage-harness.html');
  const row = chart(page).getByRole('row').filter({ hasText: '2026-01-01' });
  await expect(row.locator('td')).toHaveText(['0', '0', '$0.0000']);
  for (const metric of ['requests', 'tokens', 'cost']) {
    await chart(page).getByLabel('Chart metric').selectOption(metric);
    await expect(row.locator('.daily-bar')).toHaveCSS('width', '0px');
  }
});

test('metric selector changes rendered widths while retaining equivalent values', async ({ page }) => {
  await mockApi(page, { daily: [day('2026-01-02', 5, 100, 0.002), day('2026-01-01', 10, 50, 0.001)] });
  await page.goto('/tests/usage-harness.html');
  const rows = chart(page).locator('tbody tr');
  await expect(rows.nth(0)).toContainText('2026-01-01');
  await expect(rows.nth(0).locator('td')).toHaveText(['10', '50', '$0.0010']);
  await expect(rows.nth(1).locator('td')).toHaveText(['5', '100', '$0.0020']);
  const widths = async () => rows.locator('.daily-bar').evaluateAll((bars) => bars.map((bar) => (bar as HTMLElement).style.width));
  await expect.poll(widths).toEqual(['100%', '50%']);
  await chart(page).getByLabel('Chart metric').selectOption('tokens');
  await expect.poll(widths).toEqual(['50%', '100%']);
  await chart(page).getByLabel('Chart metric').selectOption('cost');
  await expect.poll(widths).toEqual(['50%', '100%']);
});

test('period resets history page while request details keep independent filters', async ({ page }) => {
  const calls: string[] = [];
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    calls.push(url.pathname + url.search);
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    const selected = url.searchParams.get('period') ?? 'all';
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': { ...stats([day('2026-01-01', 1, 2, 0)]), totalRequests: selected === 'all' ? 42 : 11 },
      '/api/usage/history': { history: [{ ...history[0], model: `${selected}-${selectedPage}` }], pagination: { page: selectedPage, pageSize: 20, total: 42, totalPages: 3 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(historyPanel(page).getByText('all-1')).toBeVisible();
  await expect(page.getByLabel('Usage period')).toHaveValue('all');
  await expect(page.getByText(/Detail filters are independent from the Usage period selector/)).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('all-2')).toBeVisible();
  expect(calls).toHaveLength(7);
  expect(calls[6]).toBe('/api/usage/history?page=2&pageSize=20');
  await page.getByLabel('Usage period').selectOption('24h');
  await expect(historyPanel(page).getByText('24h-1')).toBeVisible();
  await expect(chart(page).getByText(/partial UTC days/)).toBeVisible();
  expect(calls).toContain('/api/usage/stats?period=24h');
  expect(calls).toContain('/api/usage/history?period=24h&page=1&pageSize=20');
  expect(calls).toContain('/api/usage/breakdown?period=24h&limit=10');
  expect(calls).toHaveLength(10);
  await expect(historyPanel(page).getByRole('button', { name: 'Previous' })).toBeDisabled();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('24h-3')).toBeVisible();
  await expect(historyPanel(page).getByRole('button', { name: 'Next' })).toBeDisabled();
});

test('older period responses cannot replace the latest selection', async ({ page }) => {
  await monitorProcessedResponses(page);
  let release!: () => void;
  const delayed = new Promise<void>((resolve) => { release = resolve; });
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const selected = url.searchParams.get('period') ?? 'all';
    if (selected === '7d') await delayed;
    const count = selected === '7d' ? 7 : selected === '30d' ? 30 : 1;
    const periodBreakdown = {
      ...breakdown,
      providers: { items: [{ ...breakdown.providers.items[0], label: `provider-${selected}`, requests: count, totalTokens: count * 100, cost: count / 100 }], truncated: false }
    };
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': periodBreakdown,
      '/api/usage/stats': { ...stats([]), totalRequests: selected === '7d' ? 7 : selected === '30d' ? 30 : 1 },
      '/api/usage/history': { history: [{ ...history[0], model: selected }], pagination: { page: 1, pageSize: 20, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(historyPanel(page).getByText('all', { exact: true })).toBeVisible();
  await page.getByLabel('Usage period').selectOption('7d');
  await page.getByLabel('Usage period').selectOption('30d');
  await expect(historyPanel(page).getByText('30d', { exact: true })).toBeVisible();
  const providerRow = breakdownPanel(page).getByRole('row').filter({ hasText: 'provider-30d' });
  await expect(providerRow.locator('td')).toHaveText(['30', '3,000', '$0.3000']);
  release();
  await expectProcessed(page, '/api/usage/stats?period=7d');
  await expectProcessed(page, '/api/usage/history?period=7d&page=1&pageSize=20');
  await expectProcessed(page, '/api/usage/breakdown?period=7d&limit=10');
  await expect(providerRow.locator('td')).toHaveText(['30', '3,000', '$0.3000']);
  await expect(breakdownPanel(page).getByText('provider-7d')).toHaveCount(0);
  await expect(page.getByLabel('Usage period')).toHaveValue('30d');
  await expect(page.getByLabel('Usage Totals')).toContainText('30');
  await expect(historyPanel(page).getByText(/Page 1 of 1/)).toBeVisible();
  await expect(historyPanel(page).getByText('30d', { exact: true })).toBeVisible();
});

test('pricing save and reset refresh the selected period and current page', async ({ page }) => {
  const calls: string[] = [];
  let overridden = false;
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const method = route.request().method();
    calls.push(`${method} ${url.pathname}${url.search}`);
    if (url.pathname === '/api/auth/csrf') {
      await route.fulfill({ json: { csrfToken: 'fixture' } });
      return;
    }
    if (url.pathname === '/api/pricing' && method !== 'GET') overridden = method === 'PATCH';
    const currentPricing = { rates: pricing.rates, overrides: overridden ? pricing.rates : {} };
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history, pagination: { page: selectedPage, pageSize: 20, total: 21, totalPages: 2 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': currentPricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(page.getByText('priced-model')).toBeVisible();
  await page.getByLabel('Usage period').selectOption('7d');
  await expect(historyPanel(page).getByRole('button', { name: 'Next' })).toBeEnabled();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText(/Page 2 of 2/)).toBeVisible();
  await page.getByRole('button', { name: 'Edit' }).click();
  await page.getByRole('button', { name: 'Save Rate' }).click();
  await expect(page.getByRole('button', { name: 'Reset', exact: true })).toBeVisible();
  await expect(page.getByText('Saved pricing override for "priced-model".')).toBeVisible();
  expect(calls.filter((call) => call === 'GET /api/usage/history?period=7d&page=2&pageSize=20')).toHaveLength(2);
  await page.getByRole('button', { name: 'Reset', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Edit' })).toBeVisible();
  await expect(page.getByText('Reset pricing override for "priced-model".')).toBeVisible();
  expect(calls.filter((call) => call === 'GET /api/usage/history?period=7d&page=2&pageSize=20')).toHaveLength(3);
});

test('each period is sent to summary and history and history failures remain explicit', async ({ page }) => {
  const calls: string[] = [];
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    calls.push(url.pathname + url.search);
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history, pagination: { page: 1, pageSize: 20, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    const failed = url.pathname === '/api/usage/history' && url.searchParams.get('period') === '60d';
    await route.fulfill({ status: failed ? 500 : 200, json: failed ? { error: 'History failed' } : payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  for (const period of ['today', '24h', '7d', '30d', '60d']) {
    await page.getByLabel('Usage period').selectOption(period);
    await expect.poll(() => calls.includes(`/api/usage/history?period=${period}&page=1&pageSize=20`)).toBe(true);
    await expect.poll(() => calls.includes(`/api/usage/stats?period=${period}`)).toBe(true);
  }
  await expect(page.getByRole('alert')).toHaveText('Usage history: History failed');
  await expect(historyPanel(page).getByText('Usage history is unavailable.')).toBeVisible();
  await expect(page.getByText('priced-model')).toBeVisible();
  await expect(page.getByText('detail-one')).toBeVisible();
});

test('refresh clamps an out-of-range page after the history total shrinks', async ({ page }) => {
  let totalPages = 3;
  const pages: number[] = [];
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    if (url.pathname === '/api/usage/history') pages.push(selectedPage);
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history: selectedPage <= totalPages ? history : [], pagination: { page: selectedPage, pageSize: 20, total: totalPages * 20, totalPages } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(historyPanel(page).getByRole('button', { name: 'Next' })).toBeEnabled();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText(/Page 2 of 3/)).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText(/Page 3 of 3/)).toBeVisible();
  totalPages = 1;
  await historyPanel(page).getByRole('button', { name: 'Refresh' }).click();
  await expect(historyPanel(page).getByText(/Page 1 of 1/)).toBeVisible();
  expect(pages).toEqual([1, 2, 3, 3, 1]);
});

test('an older page response cannot overwrite a newer period', async ({ page }) => {
  await monitorProcessedResponses(page);
  let release!: () => void;
  let started!: () => void;
  const delayed = new Promise<void>((resolve) => { release = resolve; });
  const pending = new Promise<void>((resolve) => { started = resolve; });
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const selected = url.searchParams.get('period') ?? 'all';
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    if (url.pathname === '/api/usage/history' && selected === 'all' && selectedPage === 2) {
      started();
      await delayed;
    }
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history: [{ ...history[0], model: `${selected}-${selectedPage}` }], pagination: { page: selectedPage, pageSize: 20, total: 21, totalPages: 2 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(historyPanel(page).getByText('all-1')).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await pending;
  await page.getByLabel('Usage period').selectOption('today');
  await expect(historyPanel(page).getByText('today-1')).toBeVisible();
  release();
  await expectProcessed(page, '/api/usage/history?page=2&pageSize=20');
  await expect(page.getByLabel('Usage period')).toHaveValue('today');
  await expect(page.getByLabel('Usage Totals')).toContainText('3');
  await expect(historyPanel(page).getByText(/Page 1 of 2/)).toBeVisible();
  await expect(historyPanel(page).getByText('today-1')).toBeVisible();
});

test('mobile dashboard confines wide tables to their scroll containers', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await mockApi(page, { daily: [day('2026-01-01', 12, 345, 0.01)] });
  await page.goto('/tests/usage-harness.html');
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  const dimensions = await page.evaluate(() => ({
    viewport: document.documentElement.clientWidth,
    document: document.documentElement.scrollWidth,
    usage: document.querySelector('.usage-page')!.getBoundingClientRect().width,
    main: document.querySelector('.rx-main')!.getBoundingClientRect().width,
    historyWrap: document.querySelector('#history-heading')!.closest('section')!.querySelector('.rx-table-wrap')!.clientWidth,
    historyScroll: document.querySelector('#history-heading')!.closest('section')!.querySelector('.rx-table-wrap')!.scrollWidth
  }));
  expect(dimensions.document).toBeLessThanOrEqual(dimensions.viewport);
  expect(dimensions.main).toBeLessThanOrEqual(dimensions.viewport);
  expect(dimensions.usage).toBeLessThanOrEqual(dimensions.viewport);
  expect(dimensions.historyScroll).toBeGreaterThan(dimensions.historyWrap);
  await expect(page.getByLabel('Usage period')).toBeVisible();
  await expect(historyPanel(page).getByRole('button', { name: 'Refresh' })).toBeVisible();
});

test('delayed refresh cannot replace the subsequently selected period and page', async ({ page }) => {
  await monitorProcessedResponses(page);
  let release!: () => void;
  const delayed = new Promise<void>((resolve) => { release = resolve; });
  let blockRefresh = false;
  let blocked = 0;
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const selected = url.searchParams.get('period') ?? 'all';
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    if (blockRefresh && selected === 'all' && ['/api/usage/stats', '/api/usage/history'].includes(url.pathname)) {
      blocked++;
      await delayed;
    }
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': { ...stats([]), totalRequests: selected === 'all' ? 1 : 70 },
      '/api/usage/history': { history: [{ ...history[0], model: `${selected}-${selectedPage}` }], pagination: { page: selectedPage, pageSize: 20, total: 21, totalPages: 2 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(historyPanel(page).getByText('all-1')).toBeVisible();
  blockRefresh = true;
  await historyPanel(page).getByRole('button', { name: 'Refresh' }).click();
  await expect.poll(() => blocked).toBe(2);
  await page.getByLabel('Usage period').selectOption('7d');
  await expect(historyPanel(page).getByText('7d-1')).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('7d-2')).toBeVisible();
  release();
  await expectProcessed(page, '/api/usage/stats', 2);
  await expectProcessed(page, '/api/usage/history?page=1&pageSize=20', 2);
  await expect(page.getByLabel('Usage period')).toHaveValue('7d');
  await expect(page.getByLabel('Usage Totals')).toContainText('70');
  await expect(historyPanel(page).getByText(/Page 2 of 2/)).toBeVisible();
  await expect(historyPanel(page).getByText('7d-2')).toBeVisible();
});

test('pricing mutations refresh the period and page selected while they were pending', async ({ page }) => {
  await monitorProcessedResponses(page);
  let releaseMutation!: () => void;
  let mutationStarted!: () => void;
  let mutationPending = new Promise<void>((resolve) => { mutationStarted = resolve; });
  let mutationGate = new Promise<void>((resolve) => { releaseMutation = resolve; });
  let overridden = false;
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const method = route.request().method();
    const selected = url.searchParams.get('period') ?? 'all';
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    if (url.pathname === '/api/auth/csrf') {
      await route.fulfill({ json: { csrfToken: 'fixture' } });
      return;
    }
    if (url.pathname === '/api/pricing' && method !== 'GET') {
      mutationStarted();
      await mutationGate;
      overridden = method === 'PATCH';
    }
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': { ...stats([]), totalRequests: selected === '7d' ? 7 : selected === '30d' ? 30 : 1 },
      '/api/usage/history': { history: [{ ...history[0], model: `${selected}-${selectedPage}` }], pagination: { page: selectedPage, pageSize: 20, total: 21, totalPages: 2 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 100, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/pricing': { rates: pricing.rates, overrides: overridden ? pricing.rates : {} }
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(page.getByRole('button', { name: 'Edit' })).toBeVisible();
  await page.getByRole('button', { name: 'Edit' }).click();
  await page.getByRole('button', { name: 'Save Rate' }).click();
  await mutationPending;
  await page.getByLabel('Usage period').selectOption('7d');
  await expect(historyPanel(page).getByText('7d-1')).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('7d-2')).toBeVisible();
  releaseMutation();
  await expect(page.getByText('Saved pricing override for "priced-model".')).toBeVisible();
  await expectProcessed(page, '/api/usage/history?period=7d&page=2&pageSize=20', 2);
  await expect(page.getByLabel('Usage period')).toHaveValue('7d');
  await expect(page.getByLabel('Usage Totals')).toContainText('7');
  await expect(historyPanel(page).getByText(/Page 2 of 2/)).toBeVisible();
  await expect(historyPanel(page).getByText('7d-2')).toBeVisible();

  mutationPending = new Promise<void>((resolve) => { mutationStarted = resolve; });
  mutationGate = new Promise<void>((resolve) => { releaseMutation = resolve; });
  await page.getByRole('button', { name: 'Reset', exact: true }).click();
  await mutationPending;
  await page.getByLabel('Usage period').selectOption('30d');
  await expect(historyPanel(page).getByText('30d-1')).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('30d-2')).toBeVisible();
  releaseMutation();
  await expect(page.getByText('Reset pricing override for "priced-model".')).toBeVisible();
  await expectProcessed(page, '/api/usage/history?period=30d&page=2&pageSize=20', 2);
  await expect(page.getByLabel('Usage period')).toHaveValue('30d');
  await expect(page.getByLabel('Usage Totals')).toContainText('30');
  await expect(historyPanel(page).getByText(/Page 2 of 2/)).toBeVisible();
  await expect(historyPanel(page).getByText('30d-2')).toBeVisible();
});

import { expect, test, type Page, type Route } from '@playwright/test';
import { detailPanel, installDetailFixture } from './usage-details-fixture';

const history = [{ id: 1, timestamp: '2026-01-01T00:00:00Z', endpoint: '/example', provider: 'provider', model: 'history-model', promptTokens: 3, completionTokens: 4, cachedTokens: 2, cost: 0.000001 }];
const details = [{ id: 'detail-one', timestamp: '2026-01-01', provider: 'provider', model: 'detail-model', status: 200, data: { example: true } }];
const pricing = { rates: { 'priced-model': { input: 1, output: 2 } }, overrides: {} };
const breakdown = {
  period: 'all', start: null, end: null, limit: 10,
  providers: { items: [{ id: 'provider-1', label: 'provider', missing: false, requests: 3, promptTokens: 30, completionTokens: 70, cachedTokens: 12, totalTokens: 100, cost: 0.01 }], truncated: false },
  models: { items: [{ id: null, label: 'history-model', missing: false, requests: 3, promptTokens: 30, completionTokens: 70, cachedTokens: 12, totalTokens: 100, cost: 0.01 }], truncated: false },
  accounts: { items: [], truncated: false },
  apiKeys: { items: [], truncated: false }
};
const stats = (daily: unknown[]) => ({ totalRequests: 3, totalPromptTokens: 30, totalCompletionTokens: 70, totalCachedTokens: 12, totalCost: 0.01, daily, history: [] });
const day = (dateKey: string, requests: number, totalTokens: number, cost: number) => ({ dateKey, data: { requests, totalTokens, cost } });
const sseIdle = 'data: {"activeRequests":[],"recentRequests":[],"lastProvider":null,"errorProvider":null}\n\n';

async function mockApi(page: Page, options: { daily?: unknown[]; failStats?: boolean; failBreakdown?: boolean; failDetails?: boolean; breakdownPayload?: unknown; detailsPayload?: unknown; breakdownWait?: Promise<void>; emptyHistory?: boolean; emptyDetails?: boolean; emptyOptions?: boolean; providers?: unknown[]; sseBody?: string; wait?: Promise<void> } = {}) {
  let calls = 0;
  await page.route('**/api/**', async (route: Route) => {
    calls++;
    const path = new URL(route.request().url()).pathname;
    if (path === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: options.sseBody ?? sseIdle });
      return;
    }
    if (options.wait) await options.wait;
    if (options.breakdownWait && path === '/api/usage/breakdown') await options.breakdownWait;
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': options.breakdownPayload ?? breakdown,
      '/api/usage/stats': stats(options.daily ?? []),
      '/api/usage/history': { history: options.emptyHistory ? [] : history, pagination: { page: 1, pageSize: 10, total: options.emptyHistory ? 0 : 1, totalPages: options.emptyHistory ? 0 : 1 } },
      '/api/usage/request-details': options.detailsPayload ?? { details: options.emptyDetails ? [] : details, pagination: { page: 1, pageSize: 10, total: options.emptyDetails ? 0 : details.length, totalPages: options.emptyDetails ? 0 : 1 } },
      '/api/usage/request-details/options': options.emptyOptions ? { providers: [], models: [] } : { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: options.providers ?? [] },
      '/api/provider-nodes': { nodes: [] },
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
const topologyPanel = (page: Page) => page.getByRole('region', { name: 'Live Provider Topology' });
const recentFeedPanel = (page: Page) => page.getByRole('region', { name: 'Recent Requests' });
const periodGroup = (page: Page) => page.getByRole('group', { name: 'Usage period' });
const selectPeriod = (page: Page, label: 'Today' | '24h' | '7D' | '30D' | '60D' | 'All') =>
  periodGroup(page).getByRole('button', { name: label, exact: true }).click();
const openDetailsTab = (page: Page) => page.getByRole('tab', { name: 'Details' }).click();
const openHistory = (page: Page) => page.getByRole('group', { name: 'Details table' }).getByRole('button', { name: 'Usage history' }).click();
const openRequestDetails = (page: Page) => page.getByRole('group', { name: 'Details table' }).getByRole('button', { name: 'Request details' }).click();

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

test('live topology renders active edge without feTurbulence and updates recent feed from SSE', async ({ page }) => {
  await mockApi(page, {
    providers: [
      { provider: 'openai', name: 'OpenAI Primary', isActive: true },
      { provider: 'claude', name: 'Anthropic Main', isActive: true }
    ],
    sseBody: `data: ${JSON.stringify({
      activeRequests: [{ provider: 'openai', model: 'gpt-4o', startedAt: 100 }],
      recentRequests: [{ timestamp: '2026-01-01T00:00:00Z', provider: 'openai', model: 'gpt-4o', promptTokens: 120, completionTokens: 45, cachedTokens: 12, status: 200 }],
      lastProvider: 'claude',
      errorProvider: null
    })}\n\n`
  });
  await page.goto('/tests/usage-harness.html');
  await expect(page.getByLabel('Usage Totals')).toContainText('12');
  await expect(topologyPanel(page).locator('svg')).toBeVisible();
  await expect(topologyPanel(page).locator('.topology-edge-active')).toHaveCount(1);
  await expect(topologyPanel(page).locator('feTurbulence')).toHaveCount(0);
  await expect(topologyPanel(page).getByText('OpenAI Primary')).toBeVisible();
  await expect(topologyPanel(page).getByText('1')).toBeVisible();
  await expect(recentFeedPanel(page)).toContainText('gpt-4o');
  await expect(recentFeedPanel(page)).toContainText('120↑');
  await expect(recentFeedPanel(page)).toContainText('45↓');
});

test('recent requests feed is bounded, scrollable, and keeps its header visible', async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 900 });
  const recentRequests = Array.from({ length: 20 }, (_, index) => ({
    timestamp: '2026-01-01T00:00:00Z', provider: 'openai', model: `model-${index}`,
    promptTokens: 120, completionTokens: 45, cachedTokens: 0, status: 200
  }));
  await mockApi(page, { sseBody: `data: ${JSON.stringify({ activeRequests: [], recentRequests, lastProvider: null, errorProvider: null })}\n\n` });
  await page.goto('/tests/usage-harness.html');
  await expect(recentFeedPanel(page).locator('tbody tr')).toHaveCount(20);
  const feed = recentFeedPanel(page).locator('.recent-feed-scroll');
  const layout = await page.evaluate(() => {
    const grid = document.querySelector('.usage-live-grid')!;
    const topology = document.querySelector('.topology-card')!;
    const feed = document.querySelector('.recent-feed-card')!;
    const scroll = document.querySelector('.recent-feed-scroll')!;
    const table = document.querySelector('.recent-feed-table')!;
    const header = table.querySelector('th')!;
    const wrapper = document.querySelector('.breakdown-table-card .rx-table-wrap')!;
    const totals = document.querySelector('.usage-kpi-grid')!;
    return {
      stacked: feed.getBoundingClientRect().top >= topology.getBoundingClientRect().bottom,
      gridWidth: grid.clientWidth,
      feedWidth: feed.clientWidth,
      feedHeight: feed.getBoundingClientRect().height,
      scrollHeight: scroll.scrollHeight,
      clientHeight: scroll.clientHeight,
      overflowY: getComputedStyle(scroll).overflowY,
      scrollbarWidth: getComputedStyle(scroll).scrollbarWidth,
      headerPosition: getComputedStyle(header).position,
      overflowX: getComputedStyle(wrapper).overflowX,
      wrapperWidth: wrapper.clientWidth,
      tableWidth: wrapper.scrollWidth,
      kpiColumns: getComputedStyle(totals).gridTemplateColumns.split(' ').length
    };
  });
  expect(layout.stacked).toBe(true);
  expect(layout.feedWidth).toBeGreaterThan(layout.gridWidth - 4);
  expect(layout.feedHeight).toBeCloseTo(440, 0);
  expect(layout.scrollHeight).toBeGreaterThan(layout.clientHeight);
  expect(layout.overflowY).toBe('auto');
  expect(layout.scrollbarWidth).toBe('none');
  expect(layout.headerPosition).toBe('sticky');
  expect(layout.overflowX).toBe('auto');
  expect(layout.tableWidth).toBeGreaterThan(layout.wrapperWidth);
  expect(layout.kpiColumns).toBeLessThan(5);

  await feed.evaluate((element) => { element.scrollTop = 0; });
  await feed.hover();
  await page.mouse.wheel(0, 240);
  await expect.poll(() => feed.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);

  await feed.evaluate((element) => { element.scrollTop = 0; });
  await feed.focus();
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => feed.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);

  await page.setViewportSize({ width: 980, height: 900 });
  await expect.poll(() => recentFeedPanel(page).evaluate((element) => element.getBoundingClientRect().height)).toBeCloseTo(320, 0);
});

test('loading, empty history and refresh use the seven-column table', async ({ page }) => {
  let release!: () => void;
  const wait = new Promise<void>((resolve) => { release = resolve; });
  const calls = await mockApi(page, { emptyHistory: true, wait });
  await page.goto('/tests/usage-harness.html');
  await expect(chart(page).getByText('Loading daily usage…')).toBeVisible();
  await openDetailsTab(page);
  await openHistory(page);
  const cell = historyPanel(page).getByText('Loading usage history…');
  await expect(cell).toHaveAttribute('colspan', '7');
  await expect(historyPanel(page).getByRole('button', { name: 'Refresh' })).toBeDisabled();
  release();
  await expect(historyPanel(page).getByText('No gateway requests recorded yet.')).toHaveAttribute('colspan', '7');
  await page.getByRole('tab', { name: 'Overview' }).click();
  await expect(chart(page).getByText('No daily usage recorded yet.')).toBeVisible();
  await openDetailsTab(page);
  await openHistory(page);
  const beforeRefresh = calls();
  await historyPanel(page).getByRole('button', { name: 'Refresh' }).click();
  await expect.poll(calls).toBeGreaterThan(beforeRefresh);
  await expect(historyPanel(page).getByText('No gateway requests recorded yet.')).toBeVisible();
});

test('breakdown renders charts, dimension table without desktop overflow, and truncation cleanly', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const item = (label: string, requests: number, totalTokens: number, cost: number) => ({
    id: label, label, missing: false, requests, promptTokens: 1, completionTokens: totalTokens - 1, cachedTokens: 2, totalTokens, cost,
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
  await expect(panel.getByRole('region', { name: 'By Provider' })).toContainText('Provider A');
  await expect(panel.getByRole('region', { name: 'By Provider' }).getByText('Top 10')).toBeVisible();
  await expect(panel.getByRole('region', { name: 'Top Models' })).toContainText('Model B');

  const tableCheck = await panel.locator('.breakdown-table-card .rx-table-wrap').evaluate((el) => ({
    clientWidth: el.clientWidth,
    scrollWidth: el.scrollWidth
  }));
  expect(tableCheck.scrollWidth).toBeLessThanOrEqual(tableCheck.clientWidth);

  for (const [dim, label, secondCol, requests, input, cached, output, inputCost, cachedCost, outputCost, cost, totalTokens] of [
    ['models', 'Model B', '—', '22', '1', '2', '2,299', '—', '$0.0001', '$0.2299', '$0.2300', '2,300'],
    ['providers', 'Provider A', 'Active', '11', '1', '2', '1,199', '—', '$1.00e-4', '$0.1199', '$0.1200', '1,200'],
    ['accounts', 'Account C', 'Active', '33', '1', '2', '3,399', '—', '$0.0001', '$0.3399', '$0.3400', '3,400'],
    ['apiKeys', 'Key D', 'Active', '44', '1', '2', '4,499', '—', '$0.0001', '$0.4499', '$0.4500', '4,500']
  ] as const) {
    await panel.getByLabel('Breakdown dimension').selectOption(dim);
    const modeTabs = panel.getByRole('tablist', { name: 'Breakdown table mode' });
    await modeTabs.getByRole('tab', { name: 'Costs' }).click();
    const row = panel.locator('.breakdown-full-table tbody tr').filter({ hasText: label });
    await expect(row.getByRole('rowheader')).toHaveText(label);
    await expect(row.locator('td')).toHaveText([secondCol, requests, '—', inputCost, cachedCost, outputCost, cost]);
    await modeTabs.getByRole('tab', { name: 'Tokens' }).click();
    await expect(row.locator('td')).toHaveText([secondCol, requests, '—', input, cached, output, totalTokens]);
  }
  await expect(panel.getByText(/synthetic-hidden/)).toHaveCount(0);
});

test('usage by model expands grouped provider rows and displays combo alias attribution', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockApi(page, {
    breakdownPayload: {
      ...breakdown,
      modelDetails: [
        {
          model: 'cx/gpt-6.1-sol',
          providerId: 'openai-1',
          providerLabel: 'Weize Router',
          providerMissing: false,
          requestedModel: 'Fast',
          requests: 10,
          lastUsed: '2026-12-14T00:00:00.000Z',
          promptTokens: 600,
          completionTokens: 200,
          cachedTokens: 100,
          totalTokens: 800,
          cost: 0.8
        },
        {
          model: 'cx/gpt-6.1-sol',
          providerId: 'openai-2',
          providerLabel: 'Direct OpenAI',
          providerMissing: false,
          requestedModel: null,
          requests: 5,
          lastUsed: '2026-12-13T00:00:00.000Z',
          promptTokens: 150,
          completionTokens: 50,
          cachedTokens: 0,
          totalTokens: 200,
          cost: 0.2
        }
      ]
    }
  });
  await page.goto('/tests/usage-harness.html');
  const panel = breakdownPanel(page);
  const groupRow = panel.locator('.breakdown-full-table tbody tr.breakdown-row-group').first();
  await expect(groupRow).toContainText('cx/gpt-6.1-sol');
  await expect(groupRow).toContainText('via Fast');
  await expect(panel.locator('.breakdown-full-table tbody tr.breakdown-row-child')).toHaveCount(0);

  await groupRow.getByRole('button', { name: /Toggle cx\/gpt-6\.1-sol breakdown/ }).click();
  const childRows = panel.locator('.breakdown-full-table tbody tr.breakdown-row-child');
  await expect(childRows).toHaveCount(2);
  await expect(childRows.nth(0)).toContainText('Weize Router');
  await expect(childRows.nth(0)).toContainText('via Fast');
  await expect(childRows.nth(1)).toContainText('Direct OpenAI');

  const wrapOverflow = await panel.locator('.breakdown-table-card .rx-table-wrap').evaluate((el) => ({
    clientWidth: el.clientWidth,
    scrollWidth: el.scrollWidth
  }));
  expect(wrapOverflow.scrollWidth).toBeLessThanOrEqual(wrapOverflow.clientWidth);
});

test('empty breakdown dimensions have explicit empty states', async ({ page }) => {
  const empty = { items: [], truncated: false };
  await mockApi(page, { breakdownPayload: { ...breakdown, providers: empty, models: empty, accounts: empty, apiKeys: empty } });
  await page.goto('/tests/usage-harness.html');
  const panel = breakdownPanel(page);
  await expect(panel.getByText('No provider usage recorded.')).toBeVisible();
  await expect(panel.locator('.breakdown-chart-card').getByText('No model usage recorded.')).toBeVisible();
  for (const [dim, text] of [
    ['models', 'No model usage recorded.'],
    ['providers', 'No provider usage recorded.'],
    ['accounts', 'No account usage recorded.'],
    ['apiKeys', 'No API key usage recorded.']
  ] as const) {
    await panel.getByLabel('Breakdown dimension').selectOption(dim);
    await expect(panel.locator('.breakdown-table-card').getByText(text)).toBeVisible();
  }
});

test('request detail filters send exact values and reset to page one', async ({ page }) => {
  const detailCalls: string[] = [];
  await page.route('**/api/**', async (route: Route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
    if (url.pathname === '/api/usage/request-details') detailCalls.push(url.pathname + url.search);
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history, pagination: { page: 1, pageSize: 10, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: 2, totalPages: 2 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  const panel = detailPanel(page);
  await panel.getByLabel('Provider').selectOption('provider');
  await panel.getByLabel('Model').selectOption('detail-model');
  await panel.getByLabel('Status (100–599)').fill('418');
  await panel.getByLabel('Start date (UTC)').click();
  const calDialog = page.getByRole('dialog', { name: 'Select UTC Date Range' });
  await calDialog.getByLabel('UTC year').selectOption('2026');
  await calDialog.getByLabel('UTC month').selectOption('0');
  await calDialog.locator('button[data-date="2026-01-01"]').click();
  await calDialog.locator('button[data-date="2026-01-31"]').click();
  await calDialog.getByRole('button', { name: 'Apply' }).click();
  await expect.poll(() => detailCalls.length).toBeGreaterThan(1);
  await expect.poll(() => detailCalls.at(-1)).toBe('/api/usage/request-details?provider=provider&model=detail-model&status=418&startDate=2026-01-01&endDate=2026-01-31&page=1&pageSize=10');
  await panel.getByRole('button', { name: 'Reset filters' }).click();
  await expect.poll(() => detailCalls.at(-1)).toBe('/api/usage/request-details?page=1&pageSize=10');
});

test('inspected JSON opens in modal without horizontal scroll and clears when request details change', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockApi(page, {
    detailsPayload: {
      details: [{
        id: 'stream-1796976437-long',
        timestamp: '2026-12-11T08:07:17Z',
        provider: 'openai-compatible-chat-5963c2c0-91bb-4c99-ac83-b55a0904f397',
        model: 'cx/gpt-6.1-sol',
        status: 200,
        data: {
          provider: {
            response: {
              headers: {
                'access-control-allow-headers': 'Content-Type, Authorization, X-Requested-With, X-Custom-Very-Long-Header-Name-For-Wrapping-Test'
              }
            }
          }
        }
      }],
      pagination: { page: 1, pageSize: 10, total: 1, totalPages: 1 }
    }
  });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);

  const detailsOverflow = await detailPanel(page).locator('.details-table-wrap').evaluate((el) => ({
    clientWidth: el.clientWidth,
    scrollWidth: el.scrollWidth
  }));
  expect(detailsOverflow.scrollWidth).toBeLessThanOrEqual(detailsOverflow.clientWidth);

  await openHistory(page);
  const historyOverflow = await historyPanel(page).locator('.history-table-wrap').evaluate((el) => ({
    clientWidth: el.clientWidth,
    scrollWidth: el.scrollWidth
  }));
  expect(historyOverflow.scrollWidth).toBeLessThanOrEqual(historyOverflow.clientWidth);

  await installDetailFixture(page);
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  const panel = detailPanel(page);
  const oldRow = panel.getByRole('row').filter({ hasText: 'alpha-page-1' });
  await oldRow.getByRole('button', { name: 'Inspect JSON' }).click();
  const modal = page.getByRole('dialog', { name: /Request Detail/ });
  for (const name of ['Provider', 'Request', 'Response', 'Raw JSON']) {
    await expect(modal.getByRole('button', { name: new RegExp(`^${name}`) })).toHaveAttribute('aria-expanded', 'false');
  }
  await expect(modal.locator('.detail-json')).toHaveCount(0);
  await modal.getByRole('button', { name: /^Raw JSON/ }).click();
  await expect(modal.locator('.detail-json')).toBeVisible();
  const jsonOverflow = await modal.locator('.modal-detail-json').evaluate((el) => ({
    clientWidth: el.clientWidth,
    scrollWidth: el.scrollWidth
  }));
  expect(jsonOverflow.scrollWidth).toBeLessThanOrEqual(jsonOverflow.clientWidth);
  await modal.getByRole('button', { name: 'Close modal' }).click();
  await expect(page.getByRole('dialog', { name: /Request Detail/ })).toHaveCount(0);

  await oldRow.getByRole('button', { name: 'Inspect JSON' }).click();
  const reopened = page.getByRole('dialog', { name: /Request Detail/ });
  await expect(reopened).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog', { name: /Request Detail/ })).toHaveCount(0);

  await oldRow.getByRole('button', { name: 'Inspect JSON' }).click();
  await expect(page.getByRole('dialog', { name: /Request Detail/ })).toBeVisible();
  await panel.getByLabel('Provider').selectOption('beta');
  const replacementRow = panel.getByRole('row').filter({ hasText: 'beta-page-1' });
  await expect(replacementRow).toBeVisible();
  await expect(replacementRow.getByRole('button', { name: 'Inspect JSON' })).toBeVisible();
  await expect(page.getByRole('dialog', { name: /Request Detail/ })).toHaveCount(0);
});

test('request detail options load independently and remain available to filters', async ({ page }) => {
  await mockApi(page);
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  const panel = detailPanel(page);
  await expect(panel.getByLabel('Provider')).toContainText('provider');
  await expect(panel.getByLabel('Model')).toContainText('detail-model');
});

test('request details empty state remains actionable', async ({ page }) => {
  await mockApi(page, { emptyDetails: true, emptyOptions: true });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  const panel = detailPanel(page);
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
  await openDetailsTab(page);
  await openHistory(page);
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  await openRequestDetails(page);
  await expect(page.getByText('detail-one')).toBeVisible();
  await page.getByRole('button', { name: 'Inspect JSON' }).click();
  const modal = page.getByRole('dialog', { name: /Request Detail/ });
  await modal.getByRole('button', { name: /^Raw JSON/ }).click();
  await expect(modal.getByText('"example": true')).toBeVisible();
  await page.getByRole('button', { name: 'Close modal' }).click();
  await page.getByRole('tab', { name: 'Overview' }).click();
  release();
  await expect(breakdownPanel(page).getByRole('region', { name: 'By Provider' })).toBeVisible();
});

test('request details failure is independent and retryable', async ({ page }) => {
  const calls = await mockApi(page, { failDetails: true });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  const panel = detailPanel(page);
  await expect(panel.getByRole('alert')).toContainText('Request details');
  await openHistory(page);
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  await openRequestDetails(page);
  const beforeRetry = calls();
  await panel.getByRole('button', { name: 'Try again' }).click();
  await expect.poll(calls).toBe(beforeRetry + 1);
});

test('request detail options failure is explicit and retryable', async ({ page }) => {
  let attempts = 0;
  await page.route('**/api/**', async (route: Route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
    if (path === '/api/usage/request-details/options') {
      attempts++;
      await route.fulfill({ status: 503, json: { error: 'Unavailable' } });
      return;
    }
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history, pagination: { page: 1, pageSize: 10, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: details.length, totalPages: 1 } },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[path] });
  });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  await expect(page.getByRole('alert')).toContainText('Request detail filters');
  await page.getByRole('button', { name: 'Retry filter options' }).click();
  await expect.poll(() => attempts).toBe(2);
});

test('breakdown failure leaves other panels available', async ({ page }) => {
  await mockApi(page, { failBreakdown: true });
  await page.goto('/tests/usage-harness.html');
  await expect(page.getByRole('region', { name: 'Top Usage Breakdown' }).getByText('Usage breakdown is unavailable.')).toBeVisible();
  await openDetailsTab(page);
  await openHistory(page);
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  await openRequestDetails(page);
  await expect(detailPanel(page).getByText('detail-one')).toBeVisible();
});

test('stats failure leaves history and details available', async ({ page }) => {
  await mockApi(page, { failStats: true });
  await page.goto('/tests/usage-harness.html');
  await expect(chart(page).getByText('Daily usage is unavailable.')).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Usage summary: Server is unavailable.');
  await openDetailsTab(page);
  await openHistory(page);
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  await openRequestDetails(page);
  await expect(page.getByText('detail-one')).toBeVisible();
  await page.getByRole('button', { name: 'Inspect JSON' }).click();
  const modal = page.getByRole('dialog', { name: /Request Detail/ });
  await modal.getByRole('button', { name: /^Raw JSON/ }).click();
  await expect(modal.getByText('"example": true')).toBeVisible();
});

test('single zero day renders zero point and no area polygon', async ({ page }) => {
  await mockApi(page, { daily: [day('2026-01-01', 0, 0, 0)] });
  await page.goto('/tests/usage-harness.html');
  const svg = chart(page).getByRole('img', { name: 'Daily usage chart' });
  await expect(svg).toBeVisible();
  for (const label of ['Tokens', 'Requests', 'Cost']) {
    await chart(page).getByRole('tab', { name: label }).click();
    await expect(svg.locator('circle[data-date="2026-01-01"]')).toHaveAttribute('data-value', '0');
    await expect(svg.locator('path.daily-area-path')).toHaveCount(0);
  }
});

test('metric selector updates area chart geometry and plotted values', async ({ page }) => {
  await mockApi(page, { daily: [day('2026-01-02', 5, 100, 0.002), day('2026-01-01', 10, 50, 0.001)] });
  await page.goto('/tests/usage-harness.html');
  const svg = chart(page).getByRole('img', { name: 'Daily usage chart' });
  await expect(svg).toHaveAttribute('data-metric', 'tokens');
  await expect(svg.locator('path.daily-area-path')).toHaveCount(1);
  await expect(svg.locator('path.daily-line-path')).toHaveCount(1);
  await expect(svg.locator('circle[data-date="2026-01-01"]')).toHaveAttribute('data-value', '50');
  await expect(svg.locator('circle[data-date="2026-01-02"]')).toHaveAttribute('data-value', '100');

  const yValues = async () => svg.locator('circle[data-date]').evaluateAll((circles) =>
    circles.map((c) => Number(c.getAttribute('cy')))
  );
  const tokenYs = await yValues();
  expect(tokenYs[0]).toBeGreaterThan(tokenYs[1]);

  await chart(page).getByRole('tab', { name: 'Requests' }).click();
  await expect(svg).toHaveAttribute('data-metric', 'requests');
  await expect(svg.locator('circle[data-date="2026-01-01"]')).toHaveAttribute('data-value', '10');
  await expect(svg.locator('circle[data-date="2026-01-02"]')).toHaveAttribute('data-value', '5');
  const reqYs = await yValues();
  expect(reqYs[0]).toBeLessThan(reqYs[1]);

  await chart(page).getByRole('tab', { name: 'Cost' }).click();
  await expect(svg).toHaveAttribute('data-metric', 'cost');
  await expect(svg.locator('circle[data-date="2026-01-01"]')).toHaveAttribute('data-value', '0.001');
  await expect(svg.locator('circle[data-date="2026-01-02"]')).toHaveAttribute('data-value', '0.002');
});

test('period resets history page while request details keep independent filters', async ({ page }) => {
  const calls: string[] = [];
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
    calls.push(url.pathname + url.search);
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    const selected = url.searchParams.get('period') ?? 'all';
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': { ...stats([day('2026-01-01', 1, 2, 0)]), totalRequests: selected === 'all' ? 42 : 11 },
      '/api/usage/history': { history: [{ ...history[0], model: `${selected}-${selectedPage}` }], pagination: { page: selectedPage, pageSize: 10, total: 25, totalPages: 3 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await expect(periodGroup(page).getByRole('button', { name: 'All', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await openDetailsTab(page);
  await expect(page.getByText(/Detail filters are independent from the Usage period selector/)).toBeVisible();
  await openHistory(page);
  await expect(historyPanel(page).getByText('all-1')).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('all-2')).toBeVisible();
  expect(calls.at(-1)).toBe('/api/usage/history?page=2&pageSize=10');
  await selectPeriod(page, '24h');
  await expect(historyPanel(page).getByText('24h-1')).toBeVisible();
  expect(calls).toContain('/api/usage/stats?period=24h');
  expect(calls).toContain('/api/usage/history?period=24h&page=1&pageSize=10');
  expect(calls).toContain('/api/usage/breakdown?period=24h&limit=10');
  await expect(historyPanel(page).getByRole('button', { name: 'Previous' })).toBeDisabled();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('24h-3')).toBeVisible();
  await expect(historyPanel(page).getByRole('button', { name: 'Next' })).toBeDisabled();
  await page.getByRole('tab', { name: 'Overview' }).click();
  await expect(chart(page).getByText(/partial UTC days/)).toBeVisible();
});

test('older period responses cannot replace the latest selection', async ({ page }) => {
  await monitorProcessedResponses(page);
  let release!: () => void;
  const delayed = new Promise<void>((resolve) => { release = resolve; });
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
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
      '/api/usage/history': { history: [{ ...history[0], model: selected }], pagination: { page: 1, pageSize: 10, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await breakdownPanel(page).getByLabel('Breakdown dimension').selectOption('providers');
  await selectPeriod(page, '7D');
  await selectPeriod(page, '30D');
  const providerRow = breakdownPanel(page).locator('.breakdown-full-table tbody tr').filter({ hasText: 'provider-30d' });
  await expect(providerRow.locator('td')).toHaveText(['Active', '30', '—', '$0.0540', '$0.0360', '$0.2100', '$0.3000']);
  release();
  await expectProcessed(page, '/api/usage/stats?period=7d');
  await expectProcessed(page, '/api/usage/history?period=7d&page=1&pageSize=10');
  await expectProcessed(page, '/api/usage/breakdown?period=7d&limit=10');
  await expect(providerRow.locator('td')).toHaveText(['Active', '30', '—', '$0.0540', '$0.0360', '$0.2100', '$0.3000']);
  await expect(breakdownPanel(page).getByText('provider-7d')).toHaveCount(0);
  await expect(periodGroup(page).getByRole('button', { name: '30D' })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByLabel('Usage Totals')).toContainText('30');
  await openDetailsTab(page);
  await openHistory(page);
  await expect(historyPanel(page).getByText(/Page 1 of 1/)).toBeVisible();
  await expect(historyPanel(page).getByText('30d', { exact: true })).toBeVisible();
});

test('UTC calendar modal clears active date range and updates request details', async ({ page }) => {
  const calls = await installDetailFixture(page);
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  const panel = detailPanel(page);
  await panel.getByLabel('Start date (UTC)').click();
  const calDialog = page.getByRole('dialog', { name: 'Select UTC Date Range' });
  await calDialog.getByLabel('UTC year').selectOption('2026');
  await calDialog.getByLabel('UTC month').selectOption('0');
  await calDialog.locator('button[data-date="2026-01-10"]').click();
  await calDialog.locator('button[data-date="2026-01-20"]').click();
  await calDialog.getByRole('button', { name: 'Apply' }).click();
  await expect.poll(() => calls.at(-1)).toBe('/api/usage/request-details?startDate=2026-01-10&endDate=2026-01-20&page=1&pageSize=10');
  await expect(panel.getByLabel('Start date (UTC)')).toContainText('2026-01-10');
  await expect(panel.getByLabel('End date (UTC)')).toContainText('2026-01-20');

  await panel.getByLabel('End date (UTC)').click();
  await page.getByRole('dialog', { name: 'Select UTC Date Range' }).getByRole('button', { name: 'Clear' }).click();
  await expect.poll(() => calls.at(-1)).toBe('/api/usage/request-details?page=1&pageSize=10');
  await expect(panel.getByLabel('Start date (UTC)')).toContainText('YYYY-MM-DD');
});

test('each period is sent to summary and history and history failures remain explicit', async ({ page }) => {
  const calls: string[] = [];
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
    calls.push(url.pathname + url.search);
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history, pagination: { page: 1, pageSize: 10, total: 1, totalPages: 1 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    const failed = url.pathname === '/api/usage/history' && url.searchParams.get('period') === '60d';
    await route.fulfill({ status: failed ? 500 : 200, json: failed ? { error: 'History failed' } : payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  await openHistory(page);
  await expect(historyPanel(page).getByText('history-model')).toBeVisible();
  for (const [label, period] of [['Today', 'today'], ['24h', '24h'], ['7D', '7d'], ['30D', '30d'], ['60D', '60d']] as const) {
    await selectPeriod(page, label);
    await expect.poll(() => calls.includes(`/api/usage/history?period=${period}&page=1&pageSize=10`)).toBe(true);
    await expect.poll(() => calls.includes(`/api/usage/stats?period=${period}`)).toBe(true);
  }
  await expect(page.getByRole('alert')).toHaveText('Usage history: History failed');
  await expect(historyPanel(page).getByText('Usage history is unavailable.')).toBeVisible();
  await openRequestDetails(page);
  await expect(page.getByText('detail-one')).toBeVisible();
});

test('refresh clamps an out-of-range page after the history total shrinks', async ({ page }) => {
  let totalPages = 3;
  const pages: number[] = [];
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    if (url.pathname === '/api/usage/history') pages.push(selectedPage);
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history: selectedPage <= totalPages ? history : [], pagination: { page: selectedPage, pageSize: 10, total: totalPages * 10, totalPages } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  await openHistory(page);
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
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
    const selected = url.searchParams.get('period') ?? 'all';
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    if (url.pathname === '/api/usage/history' && selected === 'all' && selectedPage === 2) {
      started();
      await delayed;
    }
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': stats([]),
      '/api/usage/history': { history: [{ ...history[0], model: `${selected}-${selectedPage}` }], pagination: { page: selectedPage, pageSize: 10, total: 11, totalPages: 2 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  await openHistory(page);
  await expect(historyPanel(page).getByText('all-1')).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await pending;
  await selectPeriod(page, 'Today');
  await expect(historyPanel(page).getByText('today-1')).toBeVisible();
  release();
  await expectProcessed(page, '/api/usage/history?page=2&pageSize=10');
  await expect(periodGroup(page).getByRole('button', { name: 'Today' })).toHaveAttribute('aria-pressed', 'true');
  await expect(historyPanel(page).getByText(/Page 1 of 2/)).toBeVisible();
  await expect(historyPanel(page).getByText('today-1')).toBeVisible();
});

test('mobile dashboard confines wide tables and live grid to viewport', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await mockApi(page, { daily: [day('2026-01-01', 12, 345, 0.01)] });
  await page.goto('/tests/usage-harness.html');
  await expect(topologyPanel(page)).toBeVisible();
  await openDetailsTab(page);
  await openHistory(page);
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
  await expect(periodGroup(page)).toBeVisible();
  await expect(historyPanel(page).getByRole('button', { name: 'Refresh' })).toBeVisible();
});

test('delayed refresh cannot replace the subsequently selected period and page', async ({ page }) => {
  await monitorProcessedResponses(page);
  let release!: () => void;
  let started!: () => void;
  const delayed = new Promise<void>((resolve) => { release = resolve; });
  const pending = new Promise<void>((resolve) => { started = resolve; });
  let blockRefresh = false;
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({ status: 200, contentType: 'text/event-stream', body: sseIdle });
      return;
    }
    const selected = url.searchParams.get('period') ?? 'all';
    const selectedPage = Number(url.searchParams.get('page') ?? 1);
    if (blockRefresh && selected === 'all' && url.pathname === '/api/usage/history') {
      started();
      await delayed;
    }
    const payloads: Record<string, unknown> = {
      '/api/usage/breakdown': breakdown,
      '/api/usage/stats': { ...stats([]), totalRequests: selected === 'all' ? 1 : 70 },
      '/api/usage/history': { history: [{ ...history[0], model: `${selected}-${selectedPage}` }], pagination: { page: selectedPage, pageSize: 10, total: 11, totalPages: 2 } },
      '/api/usage/request-details': { details, pagination: { page: 1, pageSize: 10, total: details.length, totalPages: 1 } },
      '/api/usage/request-details/options': { providers: ['provider'], models: ['detail-model'] },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': pricing
    };
    await route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/tests/usage-harness.html');
  await openDetailsTab(page);
  await openHistory(page);
  await expect(historyPanel(page).getByText('all-1')).toBeVisible();
  blockRefresh = true;
  await historyPanel(page).getByRole('button', { name: 'Refresh' }).click();
  await pending;
  await selectPeriod(page, '7D');
  await expect(historyPanel(page).getByText('7d-1')).toBeVisible();
  await historyPanel(page).getByRole('button', { name: 'Next' }).click();
  await expect(historyPanel(page).getByText('7d-2')).toBeVisible();
  release();
  await expectProcessed(page, '/api/usage/history?page=1&pageSize=10', 2);
  await expect(periodGroup(page).getByRole('button', { name: '7D' })).toHaveAttribute('aria-pressed', 'true');
  await expect(historyPanel(page).getByText(/Page 2 of 2/)).toBeVisible();
  await expect(historyPanel(page).getByText('7d-2')).toBeVisible();
});


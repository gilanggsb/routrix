import { expect, test, type Page } from '@playwright/test';

const today = { totalRequests: 12, totalPromptTokens: 100, totalCompletionTokens: 50, totalCost: 0.25, daily: [] };
const week = { totalRequests: 20, totalPromptTokens: 100, totalCompletionTokens: 50, totalCost: 0.25, daily: [
  { dateKey: '2026-12-18', data: { requests: 5 } }, { dateKey: '2026-12-19', data: { requests: 15 } }
] };
const breakdown = { models: { items: [5, 15].map((requests, index) => ({ id: `model-${index}`, label: index ? 'model-b' : 'model-a', missing: false, requests, promptTokens: 0, completionTokens: 0, cachedTokens: 0, totalTokens: 0, cost: 0 })), truncated: false } };
const connections = [{ provider: 'alpha', isActive: true }, { provider: 'alpha', isActive: false }, { provider: 'beta', isActive: false }];

type Options = { providers?: typeof connections | null; fail?: string; truncated?: boolean; empty?: boolean; longModel?: string; waitForUsage?: Promise<void> };

async function fixture(page: Page, options: Options = {}) {
  await page.addInitScript(() => {
    class ControlledSource {
      static instances: ControlledSource[] = [];
      onmessage: ((event: { data: string }) => void) | null = null;
      onopen: (() => void) | null = null;
      onerror: (() => void) | null = null;
      closed = false;
      constructor(public url: string) { ControlledSource.instances.push(this); }
      addEventListener() {}
      close() { this.closed = true; }
    }
    Object.assign(window, { EventSource: ControlledSource, controlledSources: ControlledSource.instances });
  });
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const modelLabel = options.longModel ?? 'model-b';
    if (url.pathname.startsWith('/api/usage/')) await options.waitForUsage;
    const key = url.pathname + url.search;
    if (options.fail === key || (url.pathname === '/api/providers' && options.providers === null)) {
      await route.fulfill({ status: 503, json: { error: 'Unavailable' } });
      return;
    }
    const payloads: Record<string, unknown> = {
      '/api/auth/session': {}, '/api/settings/require-login': { requireLogin: false, isDefaultPassword: false },
      '/api/providers': { connections: (options.providers ?? connections).map((item, index) => ({ ...item, id: `connection-${index}`, name: `Connection ${index}`, priority: index, data: {} })) }, '/api/provider-nodes': { nodes: [] },
      '/api/keys': { apiKeys: [{ id: 'fixture' }] }, '/api/models': { aliases: {} }, '/api/combos': { combos: [] },
      '/api/proxy-pools': { proxyPools: [{ id: 'fixture-pool', testStatus: 'timeout' }] },
      '/api/usage/history': { history: [], pagination: { page: 1, pageSize: 10, total: 0, totalPages: 0 } },
      '/api/usage/request-details': { details: [], pagination: { page: 1, pageSize: 10, total: 0, totalPages: 0 } },
      '/api/usage/request-details/options': { providers: [], models: [] }, '/api/pricing': { rates: {}, overrides: {} },
      '/api/usage/breakdown': { providers: { items: [], truncated: false }, models: { ...breakdown.models, items: options.empty ? [] : breakdown.models.items.map((item, index) => index === 1 ? { ...item, label: modelLabel } : item), truncated: options.truncated ?? false }, accounts: { items: [], truncated: false }, apiKeys: { items: [], truncated: false } }
    };
    if (url.pathname === '/api/health') return route.fulfill({ status: 204 });
    if (url.pathname === '/api/usage/stats') return route.fulfill({ json: options.empty ? { ...today, totalRequests: 0, totalPromptTokens: 0, totalCompletionTokens: 0, totalCost: 0 } : url.searchParams.get('period') === '7d' ? week : today });
    if (!(url.pathname in payloads)) throw new Error(`Unexpected fixture route ${url.pathname}`);
    return route.fulfill({ json: payloads[url.pathname] });
  });
  await page.goto('/dashboard');
  await expect(page.getByRole('heading', { name: 'Provider Overview' })).toBeVisible();
}

async function sourceEvent(page: Page, event: 'open' | 'error' | 'message', data?: unknown) {
  await page.evaluate(({ event, data }) => {
    const source = (window as any).controlledSources[0];
    if (event === 'message') source.onmessage({ data: JSON.stringify(data) });
    else if (event === 'open') source.onopen?.();
    else source.onerror?.();
  }, { event, data });
}

const snapshot = {
  activeRequests: [{ provider: 'alpha', model: 'actual', requestedModel: null, startedAt: 100 }],
  recentRequests: Array.from({ length: 7 }, (_, i) => ({ timestamp: `2026-12-19T00:00:0${i}Z`, provider: 'alpha', model: `actual-${i}`, requestedModel: i === 0 ? 'alias' : `actual-${i}`, status: 200, promptTokens: 0, completionTokens: 0, cachedTokens: 0 })),
  lastProvider: null, errorProvider: null
};

test('actual dashboard renders fixture metrics and controlled stream lifecycle', async ({ page }) => {
  const urls: string[] = [];
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('request', (request) => { if (request.url().includes('/api/usage/')) urls.push(new URL(request.url()).pathname + new URL(request.url()).search); });
  await fixture(page);
  expect(urls).toEqual(expect.arrayContaining(['/api/usage/stats?period=today', '/api/usage/stats?period=7d', '/api/usage/breakdown?period=7d&limit=50']));
  const quick = page.getByRole('region', { name: /Quick Stats/ });
  const providers = page.getByRole('region', { name: 'Provider Overview' });
  const live = page.getByRole('region', { name: 'Live Activity' });
  await expect(quick).toContainText('12');
  await expect(quick).toContainText('150');
  await expect(quick).toContainText('$0.2500');
  await expect(providers).toContainText('1 / 2 enabled');
  await expect(providers).toContainText('0 / 1 enabled');
  await expect(page.getByRole('region', { name: 'Needs Attention' })).toContainText('beta has no enabled connection');
  await expect(page.getByRole('region', { name: 'Needs Attention' })).not.toContainText('fixture-pool');
  const usage = page.getByRole('region', { name: /Usage Overview/ });
  await expect(usage).toContainText('2026-12-18');
  await expect(usage.locator('.overview-chart li')).toHaveText([/2026-12-18.*5/, /2026-12-19.*15/]);
  await expect(usage.locator('.overview-models li')).toHaveText([/model-b.*15 requests/, /model-a.*5 requests/]);
  await expect(live).toContainText('Connecting');
  await sourceEvent(page, 'open');
  await sourceEvent(page, 'message', snapshot);
  await expect(live).toContainText('Connection: Live');
  await expect(quick.locator('.overview-active')).toContainText('1');
  await expect(live.locator('li')).toHaveCount(5);
  await expect(live.locator('li').first()).toContainText('alias → actual-0');
  await expect(live.locator('li').nth(1)).not.toContainText('→');
  await page.evaluate(() => (window as any).controlledSources[0].onmessage({ data: '{' }));
  await expect(live).toContainText('Reconnecting');
  await expect(quick.locator('.overview-active strong')).toHaveText('—');
  await sourceEvent(page, 'message', snapshot);
  await expect(live).toContainText('Live');
  await sourceEvent(page, 'error');
  await expect(live).toContainText('Reconnecting');
  await expect(quick.locator('.overview-active strong')).toHaveText('—');
  await sourceEvent(page, 'open');
  await expect(live).toContainText('Connecting');
  await expect(quick.locator('.overview-active strong')).toHaveText('—');
  await sourceEvent(page, 'message', snapshot);
  await expect(live.locator('li')).toHaveCount(5);
  await expect(live).toContainText('Live');
  expect(await page.evaluate(() => (window as any).controlledSources.length)).toBe(1);
  await sourceEvent(page, 'message', { ...snapshot, activeRequests: [] });
  await expect(quick.locator('.overview-active strong')).toHaveText('0');
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    const dimensions = await page.evaluate(() => ({ scrollWidth: document.documentElement.scrollWidth, clientWidth: document.documentElement.clientWidth }));
    console.log(`viewport ${width}: scrollWidth=${dimensions.scrollWidth} clientWidth=${dimensions.clientWidth}`);
    expect(dimensions).toEqual({ scrollWidth: width, clientWidth: width });
  }
  await page.getByRole('link', { name: 'Usage', exact: true }).first().click();
  await expect.poll(() => page.evaluate(() => (window as any).controlledSources[0].closed)).toBe(true);
  expect(errors).toEqual([]);
});

test('rejects whole malformed snapshots without fabricating recent request success', async ({ page }) => {
  await fixture(page);
  const live = page.getByRole('region', { name: 'Live Activity' });
  const active = page.locator('.overview-active strong');
  const recent = snapshot.recentRequests[0];
  const invalid = [
    { ...snapshot, recentRequests: [{ ...recent, status: undefined }] },
    { ...snapshot, recentRequests: [{ ...recent, promptTokens: '0' }] },
    { ...snapshot, activeRequests: [{ ...snapshot.activeRequests[0], model: null }] },
    { ...snapshot, activeRequests: [{ ...snapshot.activeRequests[0], startedAt: '100' }] },
    { ...snapshot, lastProvider: undefined },
    { ...snapshot, errorProvider: undefined }
  ];
  for (const payload of invalid) {
    await sourceEvent(page, 'message', snapshot);
    await expect(live).toContainText('Connection: Live');
    await sourceEvent(page, 'message', payload);
    await expect(live).toContainText('Reconnecting');
    await expect(active).toHaveText('—');
    await expect(live.locator('li')).toHaveCount(5);
  }
  await sourceEvent(page, 'message', { ...snapshot, activeRequests: [{ provider: '', model: '', requestedModel: null, startedAt: 0 }], recentRequests: [{ timestamp: '', provider: null, model: null, requestedModel: null, promptTokens: 0, completionTokens: 0, cachedTokens: 0, status: 0 }] });
  await expect(live).toContainText('Connection: Live');
  await expect(active).toHaveText('1');
});

test('no alert for enabled or unknown providers; partial usage and truncated breakdown stay honest', async ({ page }) => {
  await fixture(page, { providers: [{ provider: 'alpha', isActive: true }], truncated: true, fail: '/api/usage/stats?period=today' });
  await expect(page.getByRole('region', { name: 'Needs Attention' })).toHaveCount(0);
  await expect(page.getByText("Today's usage is unavailable.")).toBeVisible();
  await expect(page.getByText(/model breakdown is truncated/)).toBeVisible();
  await expect(page.locator('.overview-chart li')).toHaveCount(2);
});

test('provider fetch failure does not invent provider alerts or onboarding', async ({ page }) => {
  await fixture(page, { providers: null });
  await expect(page.getByText('Provider connections are unavailable.')).toBeVisible();
  await expect(page.getByRole('region', { name: 'Needs Attention' })).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Complete your configuration' })).toHaveCount(0);
});

test('empty usage and detail links remain usable', async ({ page }) => {
  await fixture(page, { empty: true });
  await expect(page.getByText('No usage recorded today.')).toBeVisible();
  await expect(page.getByRole('region', { name: /Usage Overview/ }).getByText('No usage recorded in this period.')).toHaveCount(2);
  await expect(page.getByRole('link', { name: 'Manage providers →' }).first()).toHaveAttribute('href', '/dashboard/providers');
  await expect(page.getByRole('link', { name: 'View Usage →' })).toHaveAttribute('href', '/dashboard/usage');
  await page.locator('#overview-api-path').focus();
  await page.keyboard.press('Tab');
  const button = page.getByRole('button', { name: 'Copy path' });
  await expect(button).toBeFocused();
  expect(await button.evaluate((element) => element.matches(':focus-visible'))).toBe(true);
  const focusStyle = await button.evaluate((element) => {
    const style = getComputedStyle(element);
    return { outline: style.outlineStyle, shadow: style.boxShadow };
  });
  expect(focusStyle.outline !== 'none' || focusStyle.shadow !== 'none').toBe(true);
  await page.setViewportSize({ width: 390, height: 900 });
  const dimensions = await page.evaluate(() => ({ scrollWidth: document.documentElement.scrollWidth, clientWidth: document.documentElement.clientWidth }));
  expect(dimensions).toEqual({ scrollWidth: 390, clientWidth: 390 });
  expect(await page.locator('.overview-models').count()).toBe(0);
});

test('loading state is distinct before usage responses arrive', async ({ page }) => {
  let release!: () => void;
  const usagePending = new Promise<void>((resolve) => { release = resolve; });
  await fixture(page, { waitForUsage: usagePending });
  await expect(page.getByText('Loading usage…')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Complete your configuration' })).toHaveCount(0);
  release();
  await expect(page.getByText('$0.2500')).toBeVisible();
});

test('long provider and model names fit at mobile and desktop widths', async ({ page }) => {
  const provider = 'provider-with-a-deliberately-long-name-that-must-wrap-without-overflow';
  const model = 'model-with-a-deliberately-long-name-that-must-wrap-without-overflow';
  await fixture(page, { providers: [{ provider, isActive: true }], longModel: model });
  await expect(page.getByRole('region', { name: 'Provider Overview' })).toContainText(provider);
  await expect(page.locator('.overview-models')).toContainText(model);
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    const dimensions = await page.evaluate(() => ({ scrollWidth: document.documentElement.scrollWidth, clientWidth: document.documentElement.clientWidth }));
    console.log(`long names viewport ${width}: scrollWidth=${dimensions.scrollWidth} clientWidth=${dimensions.clientWidth}`);
    expect(dimensions).toEqual({ scrollWidth: width, clientWidth: width });
  }
});

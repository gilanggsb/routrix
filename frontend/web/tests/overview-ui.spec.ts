import { expect, test, type Page } from '@playwright/test';

const today = { totalRequests: 12, totalPromptTokens: 100, totalCompletionTokens: 50, totalCost: 0.25, daily: [] };
const week = { totalRequests: 20, totalPromptTokens: 100, totalCompletionTokens: 50, totalCost: 0.25, daily: [
  { dateKey: '2026-12-18', data: { requests: 5 } }, { dateKey: '2026-12-19', data: { requests: 15 } }
] };
const breakdown = {
  models: { items: [5, 15].map((requests, index) => ({ id: `model-${index}`, label: index ? 'model-b' : 'model-a', missing: false, requests, promptTokens: 0, completionTokens: 0, cachedTokens: 0, totalTokens: 0, cost: 0 })), truncated: false },
  modelDetails: [{ model: 'actual-0', providerId: 'alpha', providerLabel: 'Connection 1', providerMissing: false, requestedModel: 'alias', requests: 1, promptTokens: 0, completionTokens: 0, cachedTokens: 0, totalTokens: 0, cost: 0 }]
};
const connections = [{ provider: 'alpha', isActive: true }, { provider: 'alpha', isActive: false }, { provider: 'beta', isActive: false }];

type Options = { noKeys?: boolean; providers?: typeof connections | null; nodes?: Array<{ id: string; name: string }>; sessionOrigin?: string; manyRouting?: boolean; fail?: string; reject?: string; truncated?: boolean; empty?: boolean; longModel?: string; waitForUsage?: Promise<void>; beforeGoto?: (page: Page) => Promise<void> };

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
    if (options.reject === key || (options.reject !== undefined && key.startsWith(options.reject))) {
      await route.abort('failed');
      return;
    }
    if (options.fail === key || (url.pathname === '/api/providers' && options.providers === null)) {
      await route.fulfill({ status: 503, json: { error: 'Unavailable' } });
      return;
    }
    const manyAliases = options.manyRouting ? Object.fromEntries(Array.from({ length: 12 }, (_, i) => [`alias-${i}`, `openai/model-${i}`])) : { 'fixture-alias': 'openai/model-a' };
    const manyCombos = options.manyRouting ? Array.from({ length: 8 }, (_, i) => ({ id: `combo-${i}`, name: `combo-${i}`, kind: 'fallback', models: ['openai/model-a', 'openai/model-b'] })) : [{ id: 'fixture-combo', name: 'fixture-combo', kind: 'fallback', models: ['openai/model-a', 'openai/model-b'] }];
    const payloads: Record<string, unknown> = {
      '/api/auth/session': options.sessionOrigin ? { authenticated: true, origin: options.sessionOrigin } : {}, '/api/settings/require-login': { requireLogin: false, isDefaultPassword: false },
      '/api/providers': { connections: (options.providers ?? connections).map((item, index) => ({ ...item, id: `connection-${index}`, name: `Connection ${index}`, priority: index, data: {} })) }, '/api/provider-nodes': { nodes: options.nodes ?? [] },
      '/api/keys': { apiKeys: options.noKeys ? [] : [{ id: 'fixture' }] }, '/api/models': { aliases: manyAliases }, '/api/combos': { combos: manyCombos },
      '/api/proxy-pools': { proxyPools: [{ id: 'fixture-pool', testStatus: 'timeout' }] },
      '/api/usage/history': { history: [], pagination: { page: 1, pageSize: 10, total: 0, totalPages: 0 } },
      '/api/usage/request-details': { details: [], pagination: { page: 1, pageSize: 10, total: 0, totalPages: 0 } },
      '/api/usage/request-details/options': { providers: [], models: [] }, '/api/pricing': { rates: {}, overrides: {} },
      '/api/usage/breakdown': { providers: { items: [], truncated: false }, models: { ...breakdown.models, items: options.empty ? [] : breakdown.models.items.map((item, index) => index === 1 ? { ...item, label: modelLabel } : item), truncated: options.truncated ?? false }, accounts: { items: [], truncated: false }, apiKeys: { items: [], truncated: false }, modelDetails: breakdown.modelDetails }
    };
    if (url.pathname === '/api/health') return route.fulfill({ status: 204 });
    if (url.pathname === '/api/usage/stats') return route.fulfill({ json: options.empty ? { ...today, totalRequests: 0, totalPromptTokens: 0, totalCompletionTokens: 0, totalCost: 0 } : url.searchParams.get('period') === '7d' ? week : today });
    if (!(url.pathname in payloads)) throw new Error(`Unexpected fixture route ${url.pathname}`);
    return route.fulfill({ json: payloads[url.pathname] });
  });
  await options.beforeGoto?.(page);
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
  const sectionOrder = await page.locator('section[aria-labelledby]').evaluateAll((nodes) => nodes.map((node) => node.getAttribute('aria-labelledby')));
  expect(sectionOrder.indexOf('overview-providers-heading')).toBeLessThan(sectionOrder.indexOf('overview-live-heading'));
  expect(sectionOrder.indexOf('overview-routing-heading')).toBeLessThan(sectionOrder.indexOf('overview-live-heading'));
  const routing = page.getByRole('region', { name: 'Routing Overview' });
  await expect(routing).toContainText('fixture-combo');
  await expect(routing).toContainText('fixture-alias');
  await expect(usage).toContainText('2026-12-18');
  await expect(usage.locator('.overview-chart li')).toHaveText([/2026-12-18.*5/, /2026-12-19.*15/]);
  await expect(page.locator('.overview-models li')).toHaveText([/model-b.*15 requests/, /model-a.*5 requests/]);
  await expect(usage.locator('.overview-line')).toHaveAttribute('d', /M .* C /);
  await expect(live).toContainText('Connecting');
  await sourceEvent(page, 'open');
  await sourceEvent(page, 'message', snapshot);
  await expect(live).toContainText('Connection: Live');
  await expect(quick.locator('.overview-active')).toContainText('1');
  await expect(live.locator('li')).toHaveCount(5);
  await expect(live.locator('li').first()).toContainText('alias → actual-0');
  await expect(live.locator('li').nth(1).locator('strong')).not.toContainText('→');
  await page.evaluate(() => (window as any).controlledSources[0].onmessage({ data: '{' }));
  await expect(live).toContainText('Disconnected');
  await expect(quick.locator('.overview-active strong')).toHaveText('—');
  await sourceEvent(page, 'message', snapshot);
  await expect(live).toContainText('Live');
  await sourceEvent(page, 'error');
  await expect(live).toContainText('Disconnected');
  await expect(quick.locator('.overview-active strong')).toHaveText('—');
  await sourceEvent(page, 'open');
  await expect(live).toContainText('Live');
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

test('routing overview renders configured combos and aliases without resource fetches', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await fixture(page);
  const routing = page.getByRole('region', { name: 'Routing Overview' });
  await expect(routing).toContainText('fixture-combo');
  await expect(routing).toContainText('Fallback · 2 models');
  await expect(routing).toContainText('fixture-alias');
  await expect(routing).toContainText('openai/model-a');
  await expect(page.getByRole('region', { name: 'Resources' })).toHaveCount(0);
  expect(errors).toEqual([]);
});

for (const destination of [
  { name: 'fixture-combo', url: '/dashboard/models?combo=fixture-combo', row: '#combo-fixture-combo', loading: 'Loading combos…' },
  { name: 'fixture-alias', url: '/dashboard/models?tab=aliases&alias=fixture-alias', row: '#alias-fixture-alias', loading: 'Loading aliases…' }
]) {
  test(`focuses and highlights ${destination.name} after delayed model data`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await fixture(page);
    const link = page.getByRole('region', { name: 'Routing Overview' })
      .getByRole('link', { name: destination.name, exact: true });
    await expect(link).toBeVisible();

    let release!: () => void;
    const pending = new Promise<void>((resolve) => { release = resolve; });
    await page.route('**/api/combos', async (route) => {
      await pending;
      await route.fallback();
    });

    const row = page.locator(destination.row);
    try {
      await link.click();
      await expect(page).toHaveURL(destination.url);
      await expect(page.getByText(destination.loading, { exact: true })).toBeVisible();
      await expect(row).toHaveCount(0);
    } finally {
      release();
    }

    await expect(row).toBeFocused();
    await expect(row).toHaveClass(/\bmodels-target-highlight\b/);
    await expect(row).toHaveCSS('outline-style', 'solid');
    await expect(row).toHaveCSS('animation-name', 'none');
    await expect(row).toBeInViewport();
    await expect(row).not.toHaveClass(/\bmodels-target-highlight\b/);
  });
}

const overviewDestinations = [
  { region: 'Usage Overview', link: 'View Usage →', url: '/dashboard/usage?target=chart', api: 'stats', group: 'usage', loading: 'Loading daily usage…', target: '#usage-chart', heading: 'Daily Usage' },
  { region: 'Top Models', link: 'View Usage →', url: '/dashboard/usage?tab=breakdown&target=models', api: 'breakdown', group: 'usage', loading: 'Loading usage breakdown…', target: '#usage-breakdown', heading: 'Top Usage Breakdown' },
  { region: 'Live Activity', link: 'Usage details →', url: '/dashboard/usage?tab=details&target=request-details', api: 'request-details', group: 'usage', loading: 'Loading sanitized request details…', target: '#request-details', heading: 'Sanitized Request Details' },
  { region: 'Provider Overview', link: 'Manage providers →', url: '/dashboard/providers?target=connections', api: 'providers', group: 'provider', loading: 'Loading providers and nodes…', target: '#provider-connections-target', heading: 'Custom Providers (Compatible Nodes)' },
  { region: 'Provider Overview', link: 'alpha', url: '/dashboard/providers?provider=alpha', api: 'providers', group: 'provider', loading: 'Loading provider details…', target: '#provider-detail-target', heading: 'alpha' },
  { region: 'Complete your configuration', link: 'Create a client API key', url: '/dashboard/keys?target=list', api: 'keys', group: 'keys', loading: 'Loading API keys…', target: '#api-keys-target', heading: 'API Keys' }
];

for (const destination of overviewDestinations) {
  test(`opens ${destination.url} from Overview after destination data loads`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await fixture(page, { noKeys: true });
    // The stream has no stable Request Details row ID; verify the panel, not a guessed row.
    if (destination.region === 'Live Activity') await sourceEvent(page, 'message', snapshot);
    const link = page.getByRole('region', { name: destination.region, exact: true })
      .getByRole('link', { name: destination.link, exact: true }).first();
    await expect(link).toBeVisible();

    const api = destination.group === 'usage' ? `/api/usage/${destination.api}` : `/api/${destination.api}`;
    const matches = (url: URL) => url.pathname === api;
    let release!: () => void;
    const pending = new Promise<void>((resolve) => { release = resolve; });
    await page.route(matches, async (route) => {
      await pending;
      await route.fallback();
    });

    const target = page.locator(destination.target);
    const heading = target.getByRole('heading', { name: destination.heading, exact: true });
    const highlighted = new RegExp(`\\b${destination.group}-target-highlight\\b`);
    const destinationRequest = page.waitForRequest((request) => new URL(request.url()).pathname === api);
    await link.click();
    await expect(page).toHaveURL(destination.url);
    await destinationRequest;
    if (destination.api === 'stats' || destination.api === 'breakdown') {
      await expect(page.getByText(destination.loading, { exact: true })).toBeVisible();
    }
    release();

    await expect(target.locator(':focus')).toHaveCount(1, { timeout: 2_000 });
    await expect(target).toHaveClass(highlighted, { timeout: 2_000 });
    await expect(heading).toBeVisible();
    await expect(target).toBeVisible();
    await expect.poll(() => target.evaluate((element) => {
      const rect = element.getBoundingClientRect();
      return rect.top < window.innerHeight && rect.bottom > 0;
    })).toBe(true);
    if (destination.region === 'Top Models') {
      await expect(target.getByRole('combobox', { name: 'Breakdown dimension' })).toHaveValue('models');
    }
    if (destination.region === 'Live Activity') {
      await expect(page.getByRole('tab', { name: /^Details/ })).toHaveAttribute('aria-selected', 'true');
    }
    if (destination.link === 'alpha') await expect(target.getByText('Connection 0', { exact: true })).toBeVisible();
    if (destination.group === 'keys') await expect(target.getByText('No API keys yet')).toBeVisible();
    await page.goBack();
    await expect(page.getByRole('heading', { name: 'Provider Overview' })).toBeVisible();
  });
}

test('routing overview keeps a partial unavailable state honest', async ({ page }) => {
  await fixture(page, { fail: '/api/models' });
  await expect(page.getByText('Routing information is unavailable.')).toBeVisible();
  await expect(page.getByRole('region', { name: 'Resources' })).toHaveCount(0);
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
    await expect(live).toContainText('Disconnected');
    await expect(active).toHaveText('—');
    await expect(live.locator('li')).toHaveCount(0);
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
  await expect(page.getByText('No usage recorded in this period.')).toHaveCount(2);
  await expect(page.getByRole('link', { name: 'Manage providers →' }).first()).toHaveAttribute('href', '/dashboard/providers?target=connections');
  await expect(page.getByRole('region', { name: 'Usage Overview' }).getByRole('link', { name: 'View Usage →' })).toHaveAttribute('href', '/dashboard/usage?target=chart');
  await expect(page.getByRole('region', { name: 'Top Models' }).getByRole('link', { name: 'View Usage →' })).toHaveAttribute('href', '/dashboard/usage?tab=breakdown&target=models');
  const button = page.getByRole('button', { name: 'Copy' });
  await expect(button).toBeVisible();
  await button.focus();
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

test('lifecycle closes and reopens SSE across visibility and unmount', async ({ page }) => {
  await fixture(page);
  await sourceEvent(page, 'open');
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await expect.poll(() => page.evaluate(() => (window as any).controlledSources[0].closed)).toBe(true);
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'visible' });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await expect.poll(() => page.evaluate(() => (window as any).controlledSources.length)).toBe(2);
  await page.getByRole('link', { name: 'Usage', exact: true }).first().click();
  await expect.poll(() => page.evaluate(() => (window as any).controlledSources[1].closed)).toBe(true);
  const count = await page.evaluate(() => (window as any).controlledSources.length);
  await page.waitForTimeout(350);
  expect(await page.evaluate(() => (window as any).controlledSources.length)).toBe(count);
});

test('rejected usage and metrics requests finalize loading with honest fallbacks', async ({ page }) => {
  await fixture(page, { reject: '/api/usage/stats' });
  await expect(page.getByText("Today's usage is unavailable.")).toBeVisible();
  await expect(page.getByText('Loading usage…')).toHaveCount(0);
  await expect(page.getByText('Some overview data could not be loaded. Refresh the page to try again.')).toBeVisible();
});

test('stale refreshes do not overwrite the newest usage response', async ({ page }) => {
  let releaseFirst!: () => void;
  let releaseSecond!: () => void;
  const first = new Promise<void>((resolve) => { releaseFirst = resolve; });
  const second = new Promise<void>((resolve) => { releaseSecond = resolve; });
  let calls = 0;
  await fixture(page, { beforeGoto: async (target) => {
    await target.route('**/api/usage/stats?period=today', async (route) => {
      calls += 1;
      if (calls === 1) { await first; await route.fulfill({ json: { ...today, totalRequests: 13 } }); }
      else { await second; await route.fulfill({ json: { ...today, totalRequests: 99 } }); }
    });
  }});
  await sourceEvent(page, 'message', snapshot);
  await sourceEvent(page, 'message', { ...snapshot, recentRequests: snapshot.recentRequests.map((item, index) => index === 0 ? { ...item, timestamp: '2026-12-19T00:01:00Z' } : item) });
  await expect.poll(() => calls).toBe(1);
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' });
    document.dispatchEvent(new Event('visibilitychange'));
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'visible' });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await expect.poll(() => calls).toBe(2);
  releaseSecond();
  await expect(page.getByRole('region', { name: /Quick Stats/ })).toContainText('99');
  releaseFirst();
  await expect(page.getByRole('region', { name: /Quick Stats/ })).toContainText('99');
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

 test('responsive layout matches overview structure and captures sanitized fixtures', async ({ page }) => {
  await fixture(page);
  await sourceEvent(page, 'message', snapshot);
  const testChat = page.getByRole('link', { name: 'Test Chat', exact: true });
  const testChatColors = await testChat.evaluate((el) => {
    const style = getComputedStyle(el);
    return { color: style.color, background: style.backgroundColor };
  });
  expect(testChatColors.color).not.toBe(testChatColors.background);

  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.waitForTimeout(250);
    const columns = await page.locator('.overview-kpis').evaluate((el) => getComputedStyle(el).gridTemplateColumns.split(' ').length);
    expect(columns).toBe(width === 390 ? 2 : 4);
    const usage = await page.locator('.overview-usage').boundingBox();
    const models = await page.locator('.overview-top-models').boundingBox();
    expect(usage && models).toBeTruthy();
    if (width === 390) {
      expect(models!.y).toBeGreaterThan(usage!.y);
      const firstModelBox = await page.locator('.overview-live li').first().locator('strong').boundingBox();
      expect(firstModelBox).toBeTruthy();
      expect(firstModelBox!.height).toBeLessThan(60);
    } else {
      expect(models!.x).toBeGreaterThan(usage!.x);
    }
    await page.screenshot({ path: `/private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode/routrix-overview/actual-${width}.png`, fullPage: true });
  }
});

test('gateway offline banner and connecting pill use honest status colors', async ({ page }) => {
  await fixture(page, { fail: '/api/health' });
  await expect(page.getByRole('heading', { name: 'Gateway Offline' })).toBeVisible();
  await expect(page.locator('.overview-gateway')).toHaveClass(/\boffline\b/);
  const pill = page.getByRole('region', { name: 'Live Activity' }).locator('.overview-pill').first();
  await expect(pill).toContainText('Connecting');
  await expect(pill).toHaveClass(/\bneutral\b/);
});

test('routing overview scrolls to align with provider overview and gateway shows copyable Base URL', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await fixture(page, { manyRouting: true, sessionOrigin: 'https://routrix.example.com' });
  await sourceEvent(page, 'message', snapshot);
  const gateway = page.locator('.overview-gateway');
  await expect(gateway).toContainText('Base URL');
  await expect(gateway.locator('code')).toHaveText('https://routrix.example.com/v1');
  const providersBox = await page.locator('.overview-providers').boundingBox();
  const routingBox = await page.locator('.overview-routing').boundingBox();
  expect(providersBox && routingBox).toBeTruthy();
  expect(Math.abs(routingBox!.height - providersBox!.height)).toBeLessThanOrEqual(2);
  const scrollMetrics = await page.locator('.overview-routing-list').evaluate((el) => ({ scrollHeight: el.scrollHeight, clientHeight: el.clientHeight }));
  expect(scrollMetrics.scrollHeight).toBeGreaterThan(scrollMetrics.clientHeight);
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.waitForTimeout(250);
    const dimensions = await page.evaluate(() => ({ scrollWidth: document.documentElement.scrollWidth, clientWidth: document.documentElement.clientWidth }));
    expect(dimensions).toEqual({ scrollWidth: width, clientWidth: width });
    await page.screenshot({ path: `/private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode/routrix-overview/actual-scroll-baseurl-${width}.png`, fullPage: true });
  }
});

test('onboarding fixture retains configuration actions', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await fixture(page, { providers: [] });
  await page.waitForTimeout(250);
  await expect(page.getByRole('heading', { name: 'Complete your configuration' })).toBeVisible();
  await page.screenshot({ path: '/private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode/routrix-overview/actual-onboarding-390.png', fullPage: true });
});

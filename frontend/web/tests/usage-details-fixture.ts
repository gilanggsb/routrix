import type { Page, Route } from '@playwright/test';

export const detailPanel = (page: Page) => page.getByRole('region', { name: 'Sanitized Request Details' });
export const detailPath = '/api/usage/request-details';

export function detailResponse(url: URL) {
  const page = Number(url.searchParams.get('page') ?? 1);
  const provider = url.searchParams.get('provider') ?? 'alpha';
  return {
    details: [{ id: `${provider}-page-${page}`, timestamp: '2026-01-01T00:00:00Z', provider, model: 'model-a', status: 200, data: { example: true } }],
    pagination: { page, pageSize: 100, total: 201, totalPages: 3 }
  };
}

export async function installDetailFixture(page: Page, overrides?: (route: Route, url: URL) => Promise<boolean>) {
  const calls: string[] = [];
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    calls.push(url.pathname + url.search);
    if (overrides && await overrides(route, url)) return;
    if (url.pathname === '/api/usage/stream') {
      await route.fulfill({
        status: 200,
        contentType: 'text/event-stream',
        body: 'data: {"activeRequests":[],"recentRequests":[],"lastProvider":null,"errorProvider":null}\n\n'
      });
      return;
    }
    const empty = { items: [], truncated: false };
    const payloads: Record<string, unknown> = {
      '/api/usage/stats': { totalRequests: 0, totalPromptTokens: 0, totalCompletionTokens: 0, totalCachedTokens: 0, totalCost: 0, daily: [], history: [] },
      '/api/usage/history': { history: [], pagination: { page: 1, pageSize: 20, total: 0, totalPages: 0 } },
      '/api/usage/breakdown': { period: 'all', start: null, end: null, limit: 10, providers: empty, models: empty, accounts: empty, apiKeys: empty },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/pricing': { rates: {}, overrides: {} },
      [detailPath]: detailResponse(url),
      [`${detailPath}/options`]: { providers: ['alpha', 'beta'], models: ['model-a', 'model-b'] }
    };
    if (!(url.pathname in payloads)) throw new Error(`Unexpected API path: ${url.pathname}`);
    await route.fulfill({ json: payloads[url.pathname] });
  });
  return calls;
}

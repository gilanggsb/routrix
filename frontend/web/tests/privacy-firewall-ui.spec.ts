import { expect, test, type Locator, type Page } from '@playwright/test';

type PrivacyMode = 'off' | 'log_only' | 'redact' | 'block';

const BADGE_COLORS = {
  neutral: {
    backgroundColor: 'rgba(41, 65, 95, 0.8)',
    color: 'rgb(200, 215, 232)'
  },
  info: {
    backgroundColor: 'rgba(120, 212, 255, 0.14)',
    color: 'rgb(120, 212, 255)'
  },
  danger: {
    backgroundColor: 'rgba(127, 29, 46, 0.28)',
    color: 'rgb(255, 143, 156)'
  },
  ok: {
    backgroundColor: 'rgba(16, 85, 57, 0.28)',
    color: 'rgb(124, 232, 180)'
  }
} as const;

const DEFAULT_CATEGORIES = {
  email: 'log_only',
  phone: 'log_only',
  nik: 'log_only',
  card: 'log_only',
  ip: 'log_only',
  credential: 'block'
};

type FixtureDetail = {
  id: string;
  timestamp: string;
  provider: string;
  model: string;
  connectionId: string | null;
  status: number;
  data: Record<string, unknown>;
};

const EMPTY_STATS = {
  totalRequests: 2,
  totalPromptTokens: 100,
  totalCompletionTokens: 50,
  totalCost: 0.01,
  daily: []
};

const EMPTY_BREAKDOWN = {
  providers: { items: [], truncated: false },
  models: { items: [], truncated: false },
  accounts: { items: [], truncated: false },
  apiKeys: { items: [], truncated: false },
  modelDetails: []
};

const PRICING_SYNC = {
  enabled: false,
  intervalHours: 24,
  lastSyncedAt: null,
  modelCount: 0,
  lastError: null,
  running: false
};

async function stubEventSource(page: Page) {
  await page.addInitScript(() => {
    class ControlledSource {
      onmessage: ((event: { data: string }) => void) | null = null;
      onopen: (() => void) | null = null;
      onerror: (() => void) | null = null;
      constructor(public url: string) {}
      addEventListener() {}
      close() {}
    }
    Object.assign(window, { EventSource: ControlledSource });
  });
}

async function mockApi(
  page: Page,
  options: {
    privacyMode?: PrivacyMode;
    details?: FixtureDetail[];
  } = {}
) {
  const mode = options.privacyMode ?? 'log_only';
  const details = options.details ?? [];

  await stubEventSource(page);
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const payloads: Record<string, unknown> = {
      '/api/auth/session': {},
      '/api/settings/require-login': { requireLogin: false, isDefaultPassword: false },
      '/api/settings': {
        fallbackStrategy: 'fallback',
        mitmSudoConfigured: false,
        privacyFirewall: {
          mode,
          categories: DEFAULT_CATEGORIES
        }
      },
      '/api/pricing/sync': PRICING_SYNC,
      '/api/pricing': { rates: {}, overrides: {} },
      '/api/providers': { connections: [] },
      '/api/provider-nodes': { nodes: [] },
      '/api/usage/stats': EMPTY_STATS,
      '/api/usage/breakdown': EMPTY_BREAKDOWN,
      '/api/usage/history': {
        history: [],
        pagination: { page: 1, pageSize: 10, total: 0, totalPages: 0 }
      },
      '/api/usage/request-details': {
        details,
        pagination: { page: 1, pageSize: 10, total: details.length, totalPages: details.length ? 1 : 0 }
      },
      '/api/usage/request-details/options': {
        providers: details.length ? ['openai'] : [],
        models: details.length ? ['gpt-4o-mini'] : []
      }
    };
    if (url.pathname === '/api/health') return route.fulfill({ status: 204 });
    if (!(url.pathname in payloads)) {
      throw new Error(`Unexpected fixture route ${url.pathname}`);
    }
    return route.fulfill({ json: payloads[url.pathname] });
  });
}

async function readBadgeColors(locator: Locator) {
  return locator.evaluate((el) => {
    const style = getComputedStyle(el);
    return {
      backgroundColor: style.backgroundColor,
      color: style.color
    };
  });
}

async function assertNoHorizontalOverflow(page: Page, width: number) {
  await page.setViewportSize({ width, height: 900 });
  await page.waitForTimeout(150);
  const dimensions = await page.evaluate(() => ({
    scrollWidth: document.documentElement.scrollWidth,
    clientWidth: document.documentElement.clientWidth
  }));
  expect(dimensions).toEqual({ scrollWidth: width, clientWidth: width });
}

test('settings privacy mode badge colors match DESIGN.md semantics', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  const cases: Array<{ mode: PrivacyMode; label: string; tone: keyof typeof BADGE_COLORS }> = [
    { mode: 'off', label: 'Mode: Off', tone: 'neutral' },
    { mode: 'log_only', label: 'Mode: Log only', tone: 'info' },
    { mode: 'redact', label: 'Mode: Redact', tone: 'info' },
    { mode: 'block', label: 'Mode: Block', tone: 'danger' }
  ];

  for (const entry of cases) {
    await page.unrouteAll({ behavior: 'ignoreErrors' });
    await mockApi(page, { privacyMode: entry.mode });
    await page.goto('/dashboard/settings');
    await expect(page.getByRole('heading', { name: 'Privacy Firewall' })).toBeVisible();

    const badge = page
      .getByRole('region', { name: 'Privacy Firewall' })
      .locator('.security-flags .rx-badge');
    await expect(badge).toHaveText(entry.label);
    await expect(badge).not.toHaveClass(/\b(ok|redacted|off)\b/);
    expect(await readBadgeColors(badge)).toEqual(BADGE_COLORS[entry.tone]);
  }

  expect(errors).toEqual([]);
});

test('settings page has no horizontal overflow at 390 px and 1440 px', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, { privacyMode: 'block' });
  await page.goto('/dashboard/settings');
  await expect(page.getByRole('heading', { name: 'Privacy Firewall' })).toBeVisible();

  for (const width of [390, 1440]) {
    await assertNoHorizontalOverflow(page, width);
    await page.screenshot({
      path: testInfo.outputPath(`settings-privacy-${width}.png`),
      fullPage: true
    });
  }

  expect(errors).toEqual([]);
});

test('request details privacy badges match DESIGN.md tones and fit 390 px and 1440 px', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, {
    details: [
      {
        id: 'det-blocked',
        timestamp: '2026-12-21T06:00:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 400,
        data: {
          privacy: {
            mode: 'block',
            findings: { 'credential:routrix-known-credential': 1, 'email:regex': 2 },
            blocked: true,
            scanMs: 3
          }
        }
      },
      {
        id: 'det-logged',
        timestamp: '2026-12-21T05:59:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'log_only',
            findings: { 'email:regex': 1 },
            blocked: false,
            scanMs: 2
          }
        }
      },
      {
        id: 'det-clean',
        timestamp: '2026-12-21T05:58:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'log_only',
            findings: {},
            blocked: false,
            scanMs: 1
          }
        }
      }
    ]
  });

  await page.goto('/dashboard/usage?tab=details');
  await expect(page.getByRole('heading', { name: 'Sanitized Request Details' })).toBeVisible();

  const blockedRow = page.locator('tbody tr', { hasText: 'det-blocked' });
  const blockedBadge = blockedRow.locator('.privacy-badge');
  await expect(blockedBadge).toHaveText('Blocked · 3');
  await expect(blockedBadge).not.toHaveClass(/\b(ok|redacted|off)\b/);
  expect(await readBadgeColors(blockedBadge)).toEqual(BADGE_COLORS.danger);

  const loggedRow = page.locator('tbody tr', { hasText: 'det-logged' });
  const loggedBadge = loggedRow.locator('.privacy-badge');
  await expect(loggedBadge).toHaveText('1 finding');
  await expect(loggedBadge).not.toHaveClass(/\b(ok|redacted|off)\b/);
  expect(await readBadgeColors(loggedBadge)).toEqual(BADGE_COLORS.info);

  const cleanRow = page.locator('tbody tr', { hasText: 'det-clean' });
  await expect(cleanRow).toBeVisible();
  await expect(cleanRow.locator('.privacy-badge')).toHaveCount(0);

  for (const width of [390, 1440]) {
    await assertNoHorizontalOverflow(page, width);
    await page.screenshot({
      path: testInfo.outputPath(`usage-details-privacy-${width}.png`),
      fullPage: true
    });
  }

  expect(errors).toEqual([]);
});

test('request detail without privacy object shows no privacy badge', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, {
    details: [
      {
        id: 'det-no-privacy',
        timestamp: '2026-12-21T05:57:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          request: { requestedModel: 'gpt-4o-mini' }
        }
      }
    ]
  });

  await page.goto('/dashboard/usage?tab=details');
  await expect(page.getByRole('heading', { name: 'Sanitized Request Details' })).toBeVisible();

  const row = page.locator('tbody tr', { hasText: 'det-no-privacy' });
  await expect(row).toBeVisible();
  await expect(row.locator('.privacy-badge')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('request details show redact counts, shadow result, and a danger privacy error badge', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, {
    details: [
      {
        id: 'det-guard-error',
        timestamp: '2026-12-21T06:02:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 500,
        data: {
          privacy: {
            mode: 'redact',
            findings: { 'card:luhn': 1 },
            blocked: false,
            scanMs: 2,
            redacted: 1,
            guardError: {
              stage: 'request',
              reason: 'rescan_found_value',
              field: 'messages[*].content',
              category: 'card'
            }
          }
        }
      },
      {
        id: 'det-redacted',
        timestamp: '2026-12-21T06:01:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'redact',
            findings: { 'email:regex': 2 },
            blocked: false,
            scanMs: 2,
            redacted: 2,
            restore: { restored: 2, unresolved: 0, nearMiss: 0, restoreInvalid: 0 }
          }
        }
      },
      {
        id: 'det-shadow',
        timestamp: '2026-12-21T06:00:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'log_only',
            findings: { 'email:regex': 1 },
            blocked: false,
            scanMs: 2,
            shadow: { ok: true }
          }
        }
      }
    ]
  });

  await page.goto('/dashboard/usage?tab=details');
  await expect(page.getByRole('heading', { name: 'Sanitized Request Details' })).toBeVisible();

  const errorRow = page.locator('tbody tr', { hasText: 'det-guard-error' });
  const errorBadge = errorRow.getByText(/^privacy error/);
  await expect(errorBadge).toBeVisible();
  await expect(errorBadge).toContainText('request/rescan_found_value');
  expect(await readBadgeColors(errorBadge)).toEqual(BADGE_COLORS.danger);

  const redactedRow = page.locator('tbody tr', { hasText: 'det-redacted' });
  const redactedBadge = redactedRow.getByText('2 redacted');
  await expect(redactedBadge).toBeVisible();
  expect(await readBadgeColors(redactedBadge)).toEqual(BADGE_COLORS.info);

  const shadowRow = page.locator('tbody tr', { hasText: 'det-shadow' });
  await expect(shadowRow.locator('.privacy-badge')).toHaveCount(1);
  await expect(shadowRow.locator('.privacy-badge')).toHaveText('1 finding');
  await expect(shadowRow.locator('.privacy-badge')).toHaveAttribute('title', /Shadow check: ok/);

  for (const width of [390, 1440]) {
    await assertNoHorizontalOverflow(page, width);
    await page.screenshot({
      path: testInfo.outputPath(`usage-details-redact-${width}.png`),
      fullPage: true
    });
  }

  expect(errors).toEqual([]);
});

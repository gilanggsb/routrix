import { expect, type Locator, type Page } from '@playwright/test';

export type PrivacyMode = 'off' | 'log_only' | 'redact' | 'block';

export const BADGE_COLORS = {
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

export const DEFAULT_CATEGORIES = {
  email: 'log_only',
  phone: 'log_only',
  nik: 'log_only',
  card: 'log_only',
  ip: 'log_only',
  person: 'log_only',
  address: 'log_only',
  credential: 'log_only',
  secret: 'log_only'
};

export type FixtureDetail = {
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

const MONITORING_HISTORY = {
  storedRequests: 0,
  capacity: 100,
  checkpointBytes: 0,
  maxBytes: 1048576,
  lastSavedAtMs: null,
  lastCleanupAtMs: null,
  status: 'empty',
  error: null
};

export async function stubEventSource(page: Page) {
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

export const DEFAULT_NER_STATUS = {
  state: 'not_installed',
  model: 'knowledgator/gliner-pii-base-v1.0 (int8)',
  license: 'Apache-2.0',
  installedVersion: null,
  version: '1',
  downloadBytes: 213284648
};

export async function mockApi(
  page: Page,
  options: {
    privacyMode?: PrivacyMode;
    details?: FixtureDetail[];
    nerStatus?: Record<string, unknown>;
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
          // A mode card sets every category, so redact/block fixtures use that action.
          categories:
            mode === 'redact' || mode === 'block'
              ? Object.fromEntries(Object.keys(DEFAULT_CATEGORIES).map((c) => [c, mode]))
              : DEFAULT_CATEGORIES
        }
      },
      '/api/privacy/findings': { days: 7, ruleCounts: {} },
      '/api/privacy/rules': {
        rules: [
          { id: 'catalog-github-pat', category: 'secret', source: 'catalog', locked: false },
          { id: 'pii-email', category: 'email', source: 'builtin', locked: false },
          { id: 'routrix-known-credential', category: 'credential', source: 'builtin', locked: true }
        ]
      },
      '/api/privacy/ner': options.nerStatus ?? DEFAULT_NER_STATUS,
      '/api/monitoring/history': MONITORING_HISTORY,
      '/api/system/version': { version: null, commit: null, channel: 'local' },
      '/api/system/update': { available: false, requested: false, status: null },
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

export async function readBadgeColors(locator: Locator) {
  return locator.evaluate((el) => {
    const style = getComputedStyle(el);
    return {
      backgroundColor: style.backgroundColor,
      color: style.color
    };
  });
}

export async function assertNoHorizontalOverflow(page: Page, width: number) {
  await page.setViewportSize({ width, height: 900 });
  await page.waitForTimeout(150);
  const dimensions = await page.evaluate(() => ({
    scrollWidth: document.documentElement.scrollWidth,
    clientWidth: document.documentElement.clientWidth
  }));
  expect(dimensions).toEqual({ scrollWidth: width, clientWidth: width });
}

export type StoredRule = {
  id: string;
  keywords: string[];
  regex: string;
  category: string;
  enabled: boolean;
};

/** Stateful settings and scan stubs: PATCH stores the rules, scan finds each rule regex. */
export async function mockRuleApi(page: Page, options: { rejectRuleId?: string } = {}) {
  await mockApi(page);
  const state: { rules: StoredRule[]; patches: unknown[]; scanBodies: unknown[] } = {
    rules: [],
    patches: [],
    scanBodies: []
  };
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path === '/api/settings' && request.method() === 'PATCH') {
      const body = request.postDataJSON() as {
        privacyFirewall: { customRules: StoredRule[] };
      };
      state.patches.push(body);
      const rejected = body.privacyFirewall.customRules.find((r) => r.id === options.rejectRuleId);
      if (rejected) {
        return route.fulfill({
          status: 400,
          json: {
            error: 'invalid privacy policy',
            ruleId: rejected.id,
            reason: 'regex does not compile or is too large'
          }
        });
      }
      state.rules = body.privacyFirewall.customRules;
      return route.fulfill({ json: {} });
    }
    if (path === '/api/settings' && request.method() === 'GET') {
      return route.fulfill({
        json: {
          fallbackStrategy: 'fallback',
          mitmSudoConfigured: false,
          privacyFirewall: {
            mode: 'log_only',
            categories: { ...DEFAULT_CATEGORIES, secret: 'redact' },
            customRules: state.rules
          }
        }
      });
    }
    if (path === '/api/privacy/scan' && request.method() === 'POST') {
      const body = request.postDataJSON() as { text: string; rules: StoredRule[] };
      state.scanBodies.push(body);
      for (const rule of body.rules) {
        try {
          new RegExp(rule.regex);
        } catch {
          return route.fulfill({
            status: 400,
            json: {
              error: 'invalid privacy policy',
              ruleId: rule.id,
              reason: 'regex does not compile or is too large'
            }
          });
        }
      }
      const findings: unknown[] = [];
      for (const rule of body.rules) {
        for (const m of body.text.matchAll(new RegExp(rule.regex, 'g'))) {
          findings.push({
            category: rule.category,
            ruleId: `custom-${rule.id}`,
            start: m.index,
            end: (m.index ?? 0) + m[0].length,
            action: 'redact'
          });
        }
      }
      return route.fulfill({
        json: { findings, counts: { total: findings.length, byCategory: {} }, offsets: 'utf16' }
      });
    }
    return route.fallback();
  });
  return state;
}

export async function addAcmeRule(page: Page) {
  await page.getByRole('button', { name: 'Add custom rule' }).click();
  await page.getByLabel('Rule id').fill('acme-token');
  await page.getByLabel('Keywords').fill('acme');
  await page.getByLabel('Regex', { exact: true }).fill('acme-[0-9]+');
  await page.getByRole('dialog').getByRole('button', { name: 'Add rule' }).click();
}

export type PrivacyTabName = 'Policy' | 'Rules' | 'Findings';

/** Switch the Privacy page tab by its visible name. */
export async function openTab(page: Page, name: PrivacyTabName) {
  const tab = page.getByRole('tab', { name, exact: true });
  await tab.click();
  await expect(tab).toHaveAttribute('aria-selected', 'true');
}

/**
 * Wait until the Privacy page is hydrated. The header button is in the static
 * HTML, so a click before hydration has no handler yet and is lost on slow CI.
 * The tab list renders only on the client, after the session check.
 */
export async function waitForPrivacyPage(page: Page) {
  await expect(page.getByRole('tab', { name: 'Policy', exact: true })).toBeVisible();
}

/** Open the Try it drawer from the page header and return it. */
export async function openTry(page: Page) {
  await waitForPrivacyPage(page);
  await page.getByRole('button', { name: 'Try it', exact: true }).click();
  const drawer = page.getByRole('dialog', { name: 'Try it' });
  await expect(drawer).toBeVisible();
  return drawer;
}

/** Close the Try it drawer with Escape. */
export async function closeTry(page: Page) {
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog', { name: 'Try it' })).toBeHidden();
}

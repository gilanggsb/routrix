import { expect, test, type Page } from '@playwright/test';
import { DEFAULT_CATEGORIES, mockApi, openTab } from './privacy-firewall-helpers';

const split = { blocked: 0, redacted: 0, logOnly: 0 };

const FINDINGS = {
  days: 7,
  totals: { total: 30, blocked: 0, redacted: 10, logOnly: 20 },
  byCategory: [],
  topRules: [
    { ruleId: 'ip', category: 'ip', total: 20, ...split, logOnly: 20 },
    { ruleId: 'catalog-generic-api-key', category: 'secret', total: 8, ...split, redacted: 8 },
    { ruleId: 'catalog-openai-key', category: 'credential', total: 2, ...split, redacted: 2 }
  ],
  ruleCounts: {},
  byApiKey: [],
  daily: [],
  heuristicPrefixes: []
};

/** Stateful stubs: PATCH stores the policy and GET returns it. */
async function mockShortcutApi(page: Page, options: { reject?: boolean } = {}) {
  await mockApi(page);
  const state = { patches: [] as Array<Record<string, unknown>>, policy: {} as Record<string, unknown> };
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path === '/api/privacy/findings') return route.fulfill({ json: FINDINGS });
    if (path === '/api/settings' && request.method() === 'PATCH') {
      const body = request.postDataJSON() as { privacyFirewall: Record<string, unknown> };
      state.patches.push(body.privacyFirewall);
      if (options.reject) return route.fulfill({ status: 500, json: { error: 'save failed' } });
      state.policy = body.privacyFirewall;
      return route.fulfill({ json: {} });
    }
    if (path === '/api/settings' && request.method() === 'GET') {
      return route.fulfill({
        json: {
          fallbackStrategy: 'fallback',
          mitmSudoConfigured: false,
          privacyFirewall: { mode: 'redact', categories: DEFAULT_CATEGORIES, ...state.policy }
        }
      });
    }
    return route.fallback();
  });
  return state;
}

async function openRules(page: Page) {
  await page.goto('/dashboard/privacy');
  await openTab(page, 'Findings');
  return page.getByRole('list', { name: 'Findings per rule' });
}

test('credential rules show no action menu', async ({ page }) => {
  await mockShortcutApi(page);
  const rules = await openRules(page);
  await expect(rules.getByRole('button', { name: 'Actions for rule ip' })).toBeVisible();
  await expect(rules.getByRole('button', { name: 'Actions for rule catalog-generic-api-key' })).toBeVisible();
  await expect(rules.getByRole('button', { name: /Actions for rule catalog-openai-key/ })).toHaveCount(0);
});

test('Set to log only asks first, then saves a ruleActions entry', async ({ page }) => {
  const state = await mockShortcutApi(page);
  const rules = await openRules(page);
  await rules.getByRole('button', { name: 'Actions for rule ip' }).click();
  await rules.getByRole('button', { name: 'Set to log only' }).click();

  const dialog = page.getByRole('dialog', { name: 'Set rule to log only?' });
  await expect(dialog).toBeVisible();
  expect(state.patches).toHaveLength(0);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toHaveCount(0);
  expect(state.patches).toHaveLength(0);

  await rules.getByRole('button', { name: 'Actions for rule ip' }).click();
  await rules.getByRole('button', { name: 'Set to log only' }).click();
  await page.getByRole('dialog', { name: 'Set rule to log only?' }).getByRole('button', { name: 'Set to log only' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.patches[0].ruleActions).toEqual({ ip: 'log_only' });
  expect(state.patches[0].disabledRules).toEqual([]);
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('Disable saves a disabledRules entry', async ({ page }) => {
  const state = await mockShortcutApi(page);
  const rules = await openRules(page);
  await rules.getByRole('button', { name: 'Actions for rule catalog-generic-api-key' }).click();
  await rules.getByRole('button', { name: 'Disable', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Disable rule?' });
  await dialog.getByRole('button', { name: 'Disable rule' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.patches[0].disabledRules).toEqual(['catalog-generic-api-key']);
});

test('a failed save shows the error and closes the dialog', async ({ page }) => {
  const state = await mockShortcutApi(page, { reject: true });
  const rules = await openRules(page);
  await rules.getByRole('button', { name: 'Actions for rule ip' }).click();
  await rules.getByRole('button', { name: 'Disable', exact: true }).click();
  await page.getByRole('dialog', { name: 'Disable rule?' }).getByRole('button', { name: 'Disable rule' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  await expect(page.getByRole('alert').first()).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

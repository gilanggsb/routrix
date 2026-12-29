import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, DEFAULT_CATEGORIES, mockApi, openTab } from './privacy-firewall-helpers';

type Patch = { privacyFirewall: Record<string, unknown> & { disabledRules: string[]; ruleActions: Record<string, string> } };

/** Stateful stub: PATCH stores the whole policy, GET returns it. Optional bigger rule list. */
async function mockTableApi(
  page: Page,
  options: { ruleActions?: Record<string, string>; rules?: unknown[] } = {}
) {
  await mockApi(page);
  const state = {
    disabledRules: [] as string[],
    ruleActions: options.ruleActions ?? ({} as Record<string, string>),
    patches: [] as Patch[]
  };
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path === '/api/privacy/rules' && options.rules) return route.fulfill({ json: { rules: options.rules } });
    if (path === '/api/settings' && request.method() === 'PATCH') {
      const body = request.postDataJSON() as Patch;
      state.patches.push(body);
      state.disabledRules = body.privacyFirewall.disabledRules;
      state.ruleActions = body.privacyFirewall.ruleActions;
      return route.fulfill({ json: {} });
    }
    if (path === '/api/settings' && request.method() === 'GET') {
      return route.fulfill({
        json: {
          fallbackStrategy: 'fallback',
          mitmSudoConfigured: false,
          privacyFirewall: {
            mode: 'log_only',
            categories: DEFAULT_CATEGORIES,
            disabledRules: state.disabledRules,
            ruleActions: state.ruleActions
          }
        }
      });
    }
    return route.fallback();
  });
  return state;
}

test('set a rule to Off: it saves in disabledRules and shows Own action', async ({ page }) => {
  const state = await mockTableApi(page);
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const row = card.locator('[data-rule-key="pii-email"]');
  await expect(row).toContainText('Built-in');
  await expect(row.locator('select option').first()).toHaveText('Same as type (Log only)');
  await expect(row).not.toContainText('Own action');

  await row.getByLabel('Action for pii-email').selectOption('off');
  await expect(row).toContainText('Own action');
  await expect(card.getByRole('checkbox', { name: /Changed only/ })).toHaveAccessibleName('Changed only (1)');
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.patches[0].privacyFirewall.disabledRules).toEqual(['pii-email']);
  expect(state.patches[0].privacyFirewall.ruleActions).toEqual({});

  await page.reload();
  await expect(card.getByLabel('Action for pii-email')).toHaveValue('off');
});

test('set a rule to Redact: it saves in ruleActions, and Same as type clears it', async ({ page }) => {
  const state = await mockTableApi(page);
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });

  await card.getByLabel('Action for catalog-github-pat').selectOption('redact');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.patches[0].privacyFirewall.ruleActions).toEqual({ 'catalog-github-pat': 'redact' });
  expect(state.patches[0].privacyFirewall.disabledRules).toEqual([]);

  await card.getByLabel('Action for catalog-github-pat').selectOption('default');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(2);
  expect(state.patches[1].privacyFirewall.ruleActions).toEqual({});
});

test('Changed only, search and data type filters narrow the table', async ({ page }) => {
  await mockTableApi(page, { ruleActions: { 'pii-email': 'block' } });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const rows = card.locator('[data-rule-key]');
  await expect(rows).toHaveCount(3);
  await expect(card.getByRole('checkbox', { name: /Changed only/ })).toHaveAccessibleName('Changed only (1)');

  await card.getByRole('checkbox', { name: /Changed only/ }).check();
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toHaveAttribute('data-rule-key', 'pii-email');
  await expect(rows.first()).toContainText('Own action');

  await card.getByRole('checkbox', { name: /Changed only/ }).uncheck();
  await card.getByLabel('Search rules').fill('GITHUB');
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toHaveAttribute('data-rule-key', 'catalog-github-pat');

  await card.getByLabel('Search rules').fill('');
  await card.getByLabel('Data type').selectOption('credential');
  await expect(rows).toHaveCount(1);
  await card.getByLabel('Search rules').fill('nothing-like-this');
  await expect(card.getByText('No rules match.')).toBeVisible();
});

test('the credential rule is locked: no select, so no Off', async ({ page }) => {
  await mockTableApi(page);
  await page.goto('/dashboard/privacy#rules');
  const row = page.locator('[data-rule-key="routrix-known-credential"]');
  await expect(row).toContainText('Always blocked');
  await expect(row.locator('select')).toHaveCount(0);
  await expect(page.locator('[data-rule-key="pii-email"] select')).toHaveCount(1);
});

test('a bad pattern in Always allow shows the server error under the input', async ({ page }) => {
  await mockTableApi(page);
  await page.route('**/api/settings', async (route) => {
    if (route.request().method() !== 'PATCH') return route.fallback();
    return route.fulfill({
      status: 400,
      json: { error: 'invalid privacy policy', ruleId: null, field: 'allowlist.regex', reason: 'invalid regex' }
    });
  });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByLabel('Match type').selectOption('regex');
  await card.getByLabel('Text to allow').fill('^sk-test-');
  await card.getByRole('button', { name: 'Add to always allow list' }).click();
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect(card.locator('#rule-controls-error')).toHaveText('invalid regex');
});

test('See in Rules opens Rules with Changed only on', async ({ page }) => {
  await mockTableApi(page, { ruleActions: { 'pii-email': 'block' } });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'See in Rules' }).click();
  await expect(page.getByRole('tab', { name: 'Rules', exact: true })).toHaveAttribute('aria-selected', 'true');
  await expect(card.getByRole('checkbox', { name: /Changed only/ })).toBeChecked();
  await expect(card.getByLabel('Data type')).toHaveValue('');
  await expect(card.locator('[data-rule-key]')).toHaveCount(1);
  await expect(card.locator('[data-rule-key="pii-email"]')).toBeVisible();

  // The tab alone still opens with no filter.
  await page.reload();
  await expect(card.getByRole('checkbox', { name: /Changed only/ })).not.toBeChecked();
  await expect(card.locator('[data-rule-key]')).toHaveCount(3);
});

test('a long rule list shows ten rules a page, and does not overflow', async ({ page }) => {
  const rules = Array.from({ length: 25 }, (_, i) => ({
    id: `catalog-provider-${String(i).padStart(3, '0')}-extended-token-name`,
    category: 'secret',
    source: 'catalog',
    locked: false
  }));
  await mockTableApi(page, { rules });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const pager = card.getByRole('navigation', { name: 'Rules pages' });
  await expect(card.locator('[data-rule-key]')).toHaveCount(10);
  await expect(pager).toContainText('1–10 of 25');
  await expect(pager.getByRole('button', { name: 'Previous page' })).toBeDisabled();
  await pager.getByRole('button', { name: 'Page 3' }).click();
  await expect(card.locator('[data-rule-key]')).toHaveCount(5);
  await expect(pager).toContainText('21–25 of 25');
  await expect(pager.getByRole('button', { name: 'Next page' })).toBeDisabled();
  await pager.getByRole('button', { name: 'Previous page' }).click();
  await expect(pager).toContainText('11–20 of 25');
  // A filter goes back to page 1; one page of results hides the pager.
  await card.getByLabel('Search rules').fill('provider-01');
  await expect(card.locator('[data-rule-key]')).toHaveCount(10);
  await expect(pager).toHaveCount(0);
  await card.getByLabel('Search rules').fill('');
  await expect(pager).toContainText('1–10 of 25');

  await assertNoHorizontalOverflow(page, 375);
  await assertNoHorizontalOverflow(page, 1440);
  await openTab(page, 'Policy');
});

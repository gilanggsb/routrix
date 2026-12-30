import { expect, test, type Page } from '@playwright/test';
import { closeTry, DEFAULT_CATEGORIES, mockApi, openTab, openTry } from './privacy-firewall-helpers';

const SAMPLE = 'token AKIAIOSFODNN7EXAMPLE here';

/** Stateful stubs: PATCH stores the controls, scan reports a catalog hit unless its rule is disabled. */
async function mockControlsApi(page: Page, options: { rejectRegex?: boolean } = {}) {
  await mockApi(page);
  const state = { disabledRules: [] as string[], allowlist: { literals: [], regex: [] }, patches: [] as unknown[] };
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path === '/api/settings' && request.method() === 'PATCH') {
      const body = request.postDataJSON() as { privacyFirewall: typeof state };
      state.patches.push(body);
      if (options.rejectRegex && body.privacyFirewall.allowlist.regex.length > 0) {
        return route.fulfill({
          status: 400,
          json: { error: 'invalid privacy policy', ruleId: null, field: 'allowlist.regex', reason: 'invalid regex' }
        });
      }
      state.disabledRules = body.privacyFirewall.disabledRules;
      state.allowlist = body.privacyFirewall.allowlist;
      return route.fulfill({ json: {} });
    }
    if (path === '/api/privacy/rules') {
      return route.fulfill({
        json: {
          rules: [
            { id: 'catalog-aws-access-token', category: 'secret', source: 'catalog', locked: false },
            { id: 'routrix-known-credential', category: 'credential', source: 'builtin', locked: true }
          ]
        }
      });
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
            allowlist: state.allowlist
          }
        }
      });
    }
    if (path === '/api/privacy/scan' && request.method() === 'POST') {
      const start = SAMPLE.indexOf('AKIA');
      const findings = state.disabledRules.includes('catalog-aws-access-token')
        ? []
        : [{ category: 'secret', ruleId: 'catalog-aws-access-token', start, end: start + 20, action: 'redact' }];
      return route.fulfill({
        json: { findings, counts: { total: findings.length, byCategory: {} }, offsets: 'utf16' }
      });
    }
    return route.fallback();
  });
  return state;
}

test('turn off a catalog rule, save, and Try it no longer shows it', async ({ page }) => {
  const state = await mockControlsApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });

  const drawer = await openTry(page);
  await drawer.getByRole('textbox', { name: 'Sample text' }).fill(SAMPLE);
  await drawer.getByRole('button', { name: 'Scan text' }).click();
  await expect(drawer.getByTestId('privacy-finding-source')).toHaveText('Catalog · aws-access-token');
  await closeTry(page);

  await openTab(page, 'Rules');
  await card.getByLabel('Action for catalog-aws-access-token').selectOption('off');
  await expect(card.locator('[data-rule-key="catalog-aws-access-token"]')).toContainText('Own action');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.disabledRules).toEqual(['catalog-aws-access-token']);

  const again = await openTry(page);
  await again.getByRole('button', { name: 'Scan text' }).click();
  await expect(again.getByText('0 findings')).toBeVisible();
  await expect(again.getByTestId('privacy-finding-source')).toHaveCount(0);
  await closeTry(page);

  await page.reload();
  await openTab(page, 'Rules');
  await expect(
    page.getByRole('region', { name: 'Privacy Firewall' }).getByLabel('Action for catalog-aws-access-token')
  ).toHaveValue('off');
});

test('Always allow: client validation shows an error under the input and blocks the entry', async ({ page }) => {
  const state = await mockControlsApi(page);
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });

  await card.getByLabel('Match type').selectOption('regex');
  const input = card.getByLabel('Text to allow');
  await input.fill('([unclosed');
  await card.getByRole('button', { name: 'Add to always allow list' }).click();
  const error = card.locator('#rule-controls-error');
  await expect(error).toContainText('does not compile');
  await expect(input).toHaveAttribute('aria-describedby', /rule-controls-error/);
  expect(state.patches).toHaveLength(0);

  await card.getByLabel('Match type').selectOption('literal');
  await input.fill('sk-test-0000');
  await input.press('Enter');
  await expect(error).toHaveCount(0);
  const chips = card.getByRole('list', { name: 'Always allow list' });
  await expect(chips).toContainText('Exact');
  await expect(chips).toContainText('sk-test-0000');
  await card.getByRole('button', { name: 'Remove sk-test-0000' }).click();
  await expect(chips).toHaveCount(0);
});

test('the Routrix credential rule has no Off in the table', async ({ page }) => {
  await mockControlsApi(page);
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const row = card.locator('[data-rule-key="routrix-known-credential"]');
  await expect(row).toContainText('Always blocked');
  await expect(row.locator('select')).toHaveCount(0);
});

test('a server field error shows under the Always allow input', async ({ page }) => {
  await mockControlsApi(page, { rejectRegex: true });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });

  await card.getByLabel('Match type').selectOption('regex');
  await card.getByLabel('Text to allow').fill('^abc$');
  await card.getByLabel('Text to allow').press('Enter');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  const error = card.locator('#rule-controls-error');
  await expect(error).toHaveText('invalid regex');
  await expect(card.getByLabel('Text to allow')).toHaveAttribute('aria-describedby', /rule-controls-error/);
});

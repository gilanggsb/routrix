import { expect, test, type Page } from '@playwright/test';
import { DEFAULT_CATEGORIES, mockApi, openTab } from './privacy-firewall-helpers';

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
      const findings = state.disabledRules.includes('aws-access-token')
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

test('disable a catalog rule, save, and Test text no longer shows it', async ({ page }) => {
  const state = await mockControlsApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByLabel('Disabled rules', { exact: true })).toBeVisible();

  await openTab(page, 'Test text');
  await card.getByRole('textbox', { name: 'Test text' }).fill(SAMPLE);
  await card.getByRole('button', { name: 'Scan text' }).click();
  await expect(card.getByTestId('privacy-finding-source')).toHaveText('Catalog · aws-access-token');

  await openTab(page, 'Policy');
  await card.getByLabel('Disabled rules', { exact: true }).fill('aws-access-token');
  await card.getByLabel('Disabled rules', { exact: true }).press('Enter');
  await expect(card.getByRole('list', { name: 'Disabled rules list' })).toContainText('aws-access-token');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.disabledRules).toEqual(['aws-access-token']);

  await openTab(page, 'Test text');
  await card.getByRole('button', { name: 'Scan text' }).click();
  await expect(card.getByText('0 findings')).toBeVisible();
  await expect(card.getByTestId('privacy-finding-source')).toHaveCount(0);

  await page.reload();
  await openTab(page, 'Policy');
  await expect(
    page.getByRole('region', { name: 'Privacy Firewall' }).getByRole('list', { name: 'Disabled rules list' })
  ).toContainText('aws-access-token');
});

test('client validation shows an error under the input and blocks the entry', async ({ page }) => {
  const state = await mockControlsApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });

  const regex = card.getByLabel('Allowed patterns', { exact: true });
  await regex.fill('([unclosed');
  await card.getByRole('button', { name: 'Add to allowed patterns' }).click();
  const error = card.locator('#rule-controls-regex-error');
  await expect(error).toContainText('does not compile');
  await expect(regex).toHaveAttribute('aria-describedby', /rule-controls-regex-error/);
  expect(state.patches).toHaveLength(0);

  await card.getByLabel('Disabled rules', { exact: true }).fill('routrix-known-credential');
  await card.getByLabel('Disabled rules', { exact: true }).press('Enter');
  await expect(card.locator('#rule-controls-disabled-error')).toContainText('Credential rules');
});

test('a server field error shows under the matching input', async ({ page }) => {
  await mockControlsApi(page, { rejectRegex: true });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });

  await card.getByLabel('Allowed patterns', { exact: true }).fill('^abc$');
  await card.getByLabel('Allowed patterns', { exact: true }).press('Enter');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  const error = card.locator('#rule-controls-regex-error');
  await expect(error).toHaveText('invalid regex');
  await expect(card.getByLabel('Allowed patterns', { exact: true })).toHaveAttribute('aria-describedby', /rule-controls-regex-error/);
});

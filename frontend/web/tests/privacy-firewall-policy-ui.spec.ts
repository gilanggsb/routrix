import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, DEFAULT_CATEGORIES, mockApi, mockRuleApi, openTab } from './privacy-firewall-helpers';

type Stored = { ruleActions: Record<string, string>; onGuardFailure: string; categories?: Record<string, string> };

/** Stateful stub: PATCH stores ruleActions and onGuardFailure, GET returns them. */
async function mockPolicyApi(page: Page, options: { rejectActions?: boolean; initial?: Partial<Stored> } = {}) {
  await mockApi(page);
  const state = {
    ruleActions: options.initial?.ruleActions ?? ({} as Record<string, string>),
    onGuardFailure: options.initial?.onGuardFailure ?? 'fail_closed',
    patches: [] as Array<{ privacyFirewall: Stored & Record<string, unknown> }>
  };
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path === '/api/settings' && request.method() === 'PATCH') {
      const body = request.postDataJSON() as { privacyFirewall: Stored & Record<string, unknown> };
      state.patches.push(body);
      if (options.rejectActions) {
        return route.fulfill({
          status: 400,
          json: { error: 'invalid privacy policy', ruleId: null, field: 'ruleActions', reason: 'unknown action' }
        });
      }
      state.ruleActions = body.privacyFirewall.ruleActions;
      state.onGuardFailure = body.privacyFirewall.onGuardFailure;
      return route.fulfill({ json: {} });
    }
    if (path === '/api/settings' && request.method() === 'GET') {
      return route.fulfill({
        json: {
          fallbackStrategy: 'fallback',
          mitmSudoConfigured: false,
          privacyFirewall: {
            mode: 'log_only',
            categories: options.initial?.categories ?? DEFAULT_CATEGORIES,
            ruleActions: state.ruleActions,
            onGuardFailure: state.onGuardFailure
          }
        }
      });
    }
    return route.fallback();
  });
  return state;
}

test('set a rule action and fail open, save, and reload shows them', async ({ page }) => {
  const state = await mockPolicyApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByTestId('privacy-unsaved')).toContainText('No unsaved changes.');
  await expect(card.getByTestId('privacy-fail-open-note')).toHaveCount(0);

  await openTab(page, 'Rules');
  await card.getByLabel('Action for catalog-github-pat').selectOption('block');
  await openTab(page, 'Policy');
  await card.getByLabel('If checking fails').selectOption('fail_open');
  await expect(card.getByTestId('privacy-fail-open-note')).toContainText('original text goes upstream unchanged');
  await expect(card.getByTestId('privacy-unsaved')).toContainText('2 unsaved changes.');

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.ruleActions).toEqual({ 'catalog-github-pat': 'block' });
  expect(state.onGuardFailure).toBe('fail_open');

  await page.reload();
  await expect(card.getByLabel('If checking fails')).toHaveValue('fail_open');
  await openTab(page, 'Rules');
  await expect(card.getByLabel('Action for catalog-github-pat')).toHaveValue('block');
});

test('saving another setting keeps stored ruleActions and onGuardFailure', async ({ page }) => {
  const state = await mockPolicyApi(page, {
    initial: { ruleActions: { 'custom-wz-key': 'log_only' }, onGuardFailure: 'fail_open' }
  });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByLabel('If checking fails')).toHaveValue('fail_open');

  await openTab(page, 'Rules');
  await card.getByLabel('Action for pii-email').selectOption('off');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.patches[0].privacyFirewall.disabledRules).toEqual(['pii-email']);
  expect(state.patches[0].privacyFirewall.ruleActions).toEqual({ 'custom-wz-key': 'log_only' });
  expect(state.patches[0].privacyFirewall.onGuardFailure).toBe('fail_open');
});

test('clear a rule action and discard changes', async ({ page }) => {
  const state = await mockPolicyApi(page, { initial: { ruleActions: { 'custom-wz-key': 'log_only' } } });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByLabel('Action for custom-wz-key').selectOption('default');
  await expect(card.locator('[data-rule-key="custom-wz-key"]')).toHaveCount(0);
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');
  await card.getByRole('button', { name: 'Discard changes' }).click();
  await expect(card.getByLabel('Action for custom-wz-key')).toHaveValue('log_only');
  expect(state.patches).toHaveLength(0);
});

test('a save error shows in the save bar, also from the Rules tab', async ({ page }) => {
  await mockPolicyApi(page, { rejectActions: true });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByLabel('Action for catalog-github-pat').selectOption('block');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  const error = card.getByTestId('privacy-save-error');
  await expect(error).toBeVisible();
  await expect(error).toContainText('Field "ruleActions": unknown action');
  await expect(card.getByTestId('custom-rules').getByRole('alert')).toHaveText('unknown action');
});

test('policy tab has no horizontal overflow at 375 px', async ({ page }) => {
  await mockPolicyApi(page, { initial: { ruleActions: { 'catalog-stripe-live-restricted-secret-key-with-extended-prefix': 'redact' } } });
  await page.goto('/dashboard/privacy');
  await page.getByLabel('If checking fails').selectOption('fail_open');
  await assertNoHorizontalOverflow(page, 375);
});

test('mode preset cards are a draft, Save asks for confirmation and keeps the other settings', async ({ page }) => {
  const state = await mockPolicyApi(page, {
    initial: { ruleActions: { 'custom-wz-key': 'log_only' }, onGuardFailure: 'fail_open' }
  });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  await expect(modes.getByRole('radio', { name: /^Log only/ })).toHaveAttribute('aria-checked', 'true');
  await modes.getByRole('radio', { name: /^Redact/ }).click();
  await expect(modes.getByRole('radio', { name: /^Redact/ })).toHaveAttribute('aria-checked', 'true');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(state.patches).toHaveLength(0);
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.getByRole('dialog').getByRole('button', { name: 'Enable Redact mode' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.patches[0].privacyFirewall.mode).toBe('redact');
  expect(state.patches[0].privacyFirewall.onGuardFailure).toBe('fail_open');
  expect(state.patches[0].privacyFirewall.ruleActions).toEqual({ 'custom-wz-key': 'log_only' });
});

test('locked Routrix credentials row is shown and not editable', async ({ page }) => {
  await mockPolicyApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByTestId('summary-block')).toContainText('Routrix credentials');
  await card.getByRole('button', { name: 'Customize per type' }).click();
  const locked = page.getByTestId('privacy-locked-credentials');
  await expect(locked).toContainText('Always blocked');
  await expect(locked.locator('select, input, [role="radio"]')).toHaveCount(0);
});

test('save bar stays in view while there are unsaved changes, at 375 px', async ({ page }) => {
  await mockPolicyApi(page);
  await page.setViewportSize({ width: 375, height: 700 });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'Customize per type' }).click();
  await card.getByRole('radiogroup', { name: 'Email' }).getByRole('radio', { name: 'Redact' }).click();
  const bar = page.getByTestId('privacy-save-bar');
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(bar).toBeInViewport();
  await assertNoHorizontalOverflow(page, 375);
});

test('Recommended saved as log_only shows as Recommended, and the Log only card logs everything', async ({ page }) => {
  const recommended = {
    email: 'redact', phone: 'redact', nik: 'redact', card: 'redact',
    ip: 'log_only', credential: 'block', secret: 'redact'
  };
  const state = await mockPolicyApi(page, { initial: { categories: recommended } });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  await expect(card.locator('.security-flags .rx-badge')).toHaveText('Mode: Recommended');
  await expect(card.getByText('Recommended actions', { exact: true })).toBeVisible();
  await expect(modes.getByRole('radio', { name: /^Log only/ })).toHaveAttribute('aria-checked', 'true');

  await modes.getByRole('radio', { name: /^Log only/ }).click();
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Switch to Log only' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  const sent = state.patches[0].privacyFirewall;
  expect(sent.mode).toBe('log_only');
  expect(Object.values(sent.categories as Record<string, string>).every((a) => a === 'log_only')).toBe(true);
});

test('Mode card: four radio cards, Active marker, recommended link and the failure select', async ({ page }) => {
  await mockPolicyApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  await expect(modes.getByRole('radio')).toHaveText([
    /^\s*Off\s+No scanning/,
    /^\s*Log only\s+Active\s+Record/,
    /^\s*Redact\s+Replace/,
    /^\s*Block\s+Reject/
  ]);
  await expect(modes.getByRole('radio', { name: /^Log only/ })).toHaveAttribute('aria-checked', 'true');
  await expect(modes.getByRole('radio', { name: /^Block/ })).toHaveAttribute('aria-checked', 'false');
  await expect(modes.getByText('Active', { exact: true })).toHaveCount(1);
  await expect(card.getByText('Each data type below can still use its own action.')).toBeVisible();

  const guard = card.getByLabel('If checking fails');
  await expect(guard.locator('option')).toHaveText(['Stop the request (safer)', 'Send it anyway (riskier)']);
  await expect(guard).toHaveValue('fail_closed');

  await card.getByRole('button', { name: 'Use recommended actions' }).click();
  await expect(card.getByTestId('privacy-unsaved')).toContainText('unsaved change');
  await expect(card.getByTestId('privacy-unsaved')).not.toContainText('No unsaved changes.');
  await expect(card.getByTestId('summary-block')).toContainText('Routrix credentials, Credential');
  await expect(card.getByTestId('summary-redact')).toContainText('Email');
  await expect(card.getByText('Changed, not saved yet.')).toBeVisible();
  await card.getByRole('button', { name: 'Customize per type' }).click();
  await expect(card.getByRole('radiogroup', { name: 'Credential' }).getByRole('radio', { name: 'Block' })).toHaveAttribute('aria-checked', 'true');
  await expect(card.getByRole('radiogroup', { name: 'Email' }).getByRole('radio', { name: 'Redact' })).toHaveAttribute('aria-checked', 'true');
});

test('What to look for: summary groups by action and shows rule exceptions', async ({ page }) => {
  await mockPolicyApi(page, {
    initial: {
      categories: { ...DEFAULT_CATEGORIES, email: 'redact', secret: 'block' },
      ruleActions: { 'catalog-github-pat': 'log_only', 'pii-email': 'block' }
    }
  });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const lines = card.getByTestId('privacy-summary').locator('.sumline');
  await expect(lines.nth(0)).toContainText(/Block\s+Routrix credentials, Secret/);
  await expect(lines.nth(1)).toContainText(/Redact\s+Email/);
  await expect(lines.nth(2)).toContainText('Log only');
  await expect(lines.nth(2)).not.toContainText('Person name');
  await expect(card.getByTestId('privacy-own-actions')).toContainText('2 rules have their own action.');
  await card.getByRole('button', { name: 'Customize per type' }).click();
  await expect(card.getByRole('button', { name: '1 rule differs' })).toHaveCount(2);
  await card.getByRole('button', { name: '1 rule differs' }).first().click();
  await expect(page.getByRole('tab', { name: 'Rules', exact: true })).toHaveAttribute('aria-selected', 'true');
  await expect(card.getByLabel('Data type')).toHaveValue('email');
  await expect(card.getByRole('checkbox', { name: /Changed only/ })).toBeChecked();
  await expect(card.locator('[data-rule-key]')).toHaveCount(1);
  await expect(card.locator('[data-rule-key="pii-email"]')).toBeVisible();
});

test('Customize per type: segmented change, keys, changed marker, Save sends it', async ({ page }) => {
  const state = await mockPolicyApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'Customize per type' }).click();
  await expect(card.getByRole('button', { name: 'Done' })).toBeVisible();
  const email = card.getByRole('radiogroup', { name: 'Email' });
  await expect(email.getByRole('radio')).toHaveText(['Log only', 'Redact', 'Block']);
  await email.getByRole('radio', { name: 'Redact' }).click();
  await expect(card.getByTestId('privacy-cat-email')).toContainText('(changed)');
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');
  await email.getByRole('radio', { name: 'Redact' }).press('ArrowRight');
  await expect(email.getByRole('radio', { name: 'Block' })).toHaveAttribute('aria-checked', 'true');
  await expect(email.getByRole('radio', { name: 'Block' })).toBeFocused();
  await expect(card.getByTestId('privacy-category-list').getByRole('radiogroup', { name: 'Person name' })).toHaveCount(0);

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect((state.patches[0].privacyFirewall.categories as Record<string, string>).email).toBe('block');
});

test('mode Off hides the summary and the Customize button', async ({ page }) => {
  await mockApi(page, { privacyMode: 'off' });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByText('Mode is Off, so nothing is checked.')).toBeVisible();
  await expect(card.getByRole('button', { name: 'Customize per type' })).toHaveCount(0);
  await expect(card.getByTestId('privacy-summary')).toHaveCount(0);
});

test('Mode card has no horizontal overflow at 375 px', async ({ page }) => {
  await mockPolicyApi(page);
  await page.goto('/dashboard/privacy');
  await assertNoHorizontalOverflow(page, 375);
});

test('address action saves, and the stored person action and old ner settings are handled', async ({ page }) => {
  const state = await mockPolicyApi(page, { initial: { categories: { ...DEFAULT_CATEGORIES, person: 'redact' } } });
  await page.route('**/api/settings', async (route) => {
    if (route.request().method() !== 'GET' || state.patches.length) return route.fallback();
    return route.fulfill({
      json: {
        fallbackStrategy: 'fallback',
        mitmSudoConfigured: false,
        privacyFirewall: {
          mode: 'log_only',
          categories: { ...DEFAULT_CATEGORIES, person: 'redact' },
          ner: { enabled: true, thresholds: { person: 0.5, address: 0.3 } }
        }
      }
    });
  });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByTestId('privacy-unsaved')).toContainText('No unsaved changes.');
  await expect(card.getByTestId('privacy-detection-note')).toContainText('Names are found only by custom rules');
  await card.getByRole('button', { name: 'Customize per type' }).click();
  await expect(card.getByTestId('privacy-cat-person')).toHaveCount(0);
  await card.getByRole('radiogroup', { name: 'Address', exact: true }).getByRole('radio', { name: 'Redact' }).click();
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  const sent = state.patches[0].privacyFirewall;
  expect(sent).not.toHaveProperty('ner');
  expect(sent.categories).toMatchObject({ address: 'redact', person: 'redact' });
});

test('a custom rule can use the Person name type and is saved', async ({ page }) => {
  const state = await mockRuleApi(page);
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'Add custom rule' }).click();
  await page.getByLabel('Rule id').fill('client-names');
  await page.getByLabel('Keywords').fill('budi');
  await page.getByLabel('Regex', { exact: true }).fill('Budi Santoso');
  await page.getByRole('dialog').getByLabel('Category').selectOption('person');
  await page.getByRole('dialog').getByRole('button', { name: 'Add rule' }).click();
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.rules).toEqual([expect.objectContaining({ id: 'client-names', category: 'person' })]);
});

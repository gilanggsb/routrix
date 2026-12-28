import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, DEFAULT_CATEGORIES, mockApi, openTab } from './privacy-firewall-helpers';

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

  await card.getByRole('button', { name: 'Add rule action' }).click();
  await card.getByLabel('Rule id 1').fill('catalog-github-pat');
  await card.getByLabel('Action for rule 1').selectOption('block');
  await card.getByLabel('If checking fails').selectOption('fail_open');
  await expect(card.getByTestId('privacy-fail-open-note')).toContainText('original text goes upstream unchanged');
  await expect(card.getByTestId('privacy-unsaved')).toContainText('2 unsaved changes.');

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.ruleActions).toEqual({ 'catalog-github-pat': 'block' });
  expect(state.onGuardFailure).toBe('fail_open');

  await page.reload();
  await expect(card.getByLabel('Rule id 1')).toHaveValue('catalog-github-pat');
  await expect(card.getByLabel('Action for rule 1')).toHaveValue('block');
  await expect(card.getByLabel('If checking fails')).toHaveValue('fail_open');
});

test('saving another setting keeps stored ruleActions and onGuardFailure', async ({ page }) => {
  const state = await mockPolicyApi(page, {
    initial: { ruleActions: { 'custom-wz-key': 'log_only' }, onGuardFailure: 'fail_open' }
  });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByLabel('If checking fails')).toHaveValue('fail_open');

  await card.getByLabel('Disabled rules', { exact: true }).fill('aws-access-token');
  await card.getByLabel('Disabled rules', { exact: true }).press('Enter');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.patches[0].privacyFirewall.ruleActions).toEqual({ 'custom-wz-key': 'log_only' });
  expect(state.patches[0].privacyFirewall.onGuardFailure).toBe('fail_open');
});

test('remove a row and discard changes', async ({ page }) => {
  const state = await mockPolicyApi(page, { initial: { ruleActions: { 'custom-wz-key': 'log_only' } } });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'Remove rule action 1' }).click();
  await expect(card.getByLabel('Rule id 1')).toHaveCount(0);
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');
  await card.getByRole('button', { name: 'Discard changes' }).click();
  await expect(card.getByLabel('Rule id 1')).toHaveValue('custom-wz-key');
  expect(state.patches).toHaveLength(0);
});

test('a blank rule id is blocked before saving', async ({ page }) => {
  const state = await mockPolicyApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'Add rule action' }).click();
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect(card.locator('#rule-actions-error-0')).toHaveText('Enter a rule id.');
  expect(state.patches).toHaveLength(0);
});

test('a save error shows in the save bar, also from the Custom rules tab', async ({ page }) => {
  await mockPolicyApi(page, { rejectActions: true });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'Add rule action' }).click();
  await card.getByLabel('Rule id 1').fill('catalog-github-pat');
  await openTab(page, 'Custom rules');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  const error = card.getByTestId('privacy-save-error');
  await expect(error).toBeVisible();
  await expect(error).toContainText('Field "ruleActions": unknown action');
});

test('policy tab has no horizontal overflow at 375 px', async ({ page }) => {
  await mockPolicyApi(page, { initial: { ruleActions: { 'catalog-stripe-live-restricted-secret-key-with-extended-prefix': 'redact' } } });
  await page.goto('/dashboard/privacy');
  await page.getByLabel('If checking fails').selectOption('fail_open');
  await assertNoHorizontalOverflow(page, 375);
});

test('mode preset cards ask for confirmation and keep the other settings', async ({ page }) => {
  const state = await mockPolicyApi(page, {
    initial: { ruleActions: { 'custom-wz-key': 'log_only' }, onGuardFailure: 'fail_open' }
  });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  await expect(modes.getByRole('radio', { name: /^Log only/ })).toHaveAttribute('aria-checked', 'true');
  await modes.getByRole('radio', { name: /^Redact/ }).click();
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
  const locked = page.getByTestId('privacy-locked-credentials');
  await expect(locked).toContainText('Block (locked)');
  await expect(locked.locator('select, input')).toHaveCount(0);
});

test('save bar stays in view while there are unsaved changes, at 375 px', async ({ page }) => {
  await mockPolicyApi(page);
  await page.setViewportSize({ width: 375, height: 700 });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByLabel('Email', { exact: true }).selectOption('redact');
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
  await expect(card.locator('#privacy-cat-credential')).toHaveValue('block');
  await expect(card.getByLabel('Email', { exact: true })).toHaveValue('redact');
});

test('Mode card has no horizontal overflow at 375 px', async ({ page }) => {
  await mockPolicyApi(page);
  await page.goto('/dashboard/privacy');
  await assertNoHorizontalOverflow(page, 375);
});

import { expect, test, type Page } from '@playwright/test';
import { DEFAULT_CATEGORIES, mockApi, openTab } from './privacy-firewall-helpers';

type Patch = { privacyFirewall: Record<string, unknown> & { mode: string; categories: Record<string, string> } };

/** Stub: GET returns a saved log_only policy, PATCH records the body and succeeds. */
async function mockSaveApi(page: Page, options: { rejectPatch?: boolean } = {}) {
  await mockApi(page);
  const patches: Patch[] = [];
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path === '/api/settings' && request.method() === 'PATCH') {
      patches.push(request.postDataJSON() as Patch);
      if (options.rejectPatch) {
        return route.fulfill({
          status: 400,
          json: { error: 'invalid privacy policy', ruleId: null, field: 'ruleActions', reason: 'unknown action' }
        });
      }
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
            ruleActions: {},
            onGuardFailure: 'fail_closed'
          }
        }
      });
    }
    return route.fallback();
  });
  return patches;
}

const SAVE = { name: 'Save privacy settings' };

test('picking a mode is a draft: the Save bar counts 1 and nothing is sent', async ({ page }) => {
  const patches = await mockSaveApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  await modes.getByRole('radio', { name: /^Redact/ }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(modes.getByRole('radio', { name: /^Redact/ })).toHaveAttribute('aria-checked', 'true');
  await expect(modes.getByText('Active', { exact: true })).toHaveCount(1);
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');
  await expect(card.getByTestId('privacy-change-list')).toHaveText('Mode: Log only -> Redact');
  expect(patches).toHaveLength(0);

  // Picking the saved mode again clears the draft.
  await modes.getByRole('radio', { name: /^Log only/ }).click();
  await expect(card.getByTestId('privacy-unsaved')).toContainText('No unsaved changes.');
  await expect(card.getByTestId('privacy-change-list')).toHaveCount(0);
});

test('Save asks to confirm a mode change: Cancel keeps every draft, Confirm sends one PATCH', async ({ page }) => {
  const patches = await mockSaveApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  await card.getByLabel('If checking fails').selectOption('fail_open');
  await modes.getByRole('radio', { name: /^Block/ }).click();
  await openTab(page, 'Rules');
  await card.getByLabel('Action for catalog-github-pat').selectOption('log_only');
  await card.getByLabel('Action for pii-email').selectOption('off');
  await expect(card.getByTestId('privacy-unsaved')).toContainText('4 unsaved changes.');

  await card.getByRole('button', SAVE).click();
  const dialog = page.getByRole('dialog', { name: 'Switch to Block mode?' });
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toHaveCount(0);
  expect(patches).toHaveLength(0);
  await expect(card.getByTestId('privacy-unsaved')).toContainText('4 unsaved changes.');
  await openTab(page, 'Policy');
  await expect(modes.getByRole('radio', { name: /^Block/ })).toHaveAttribute('aria-checked', 'true');
  await expect(card.getByLabel('If checking fails')).toHaveValue('fail_open');

  await card.getByRole('button', SAVE).click();
  await dialog.getByRole('button', { name: 'Enable Block mode' }).click();
  await expect.poll(() => patches.length).toBe(1);
  const sent = patches[0].privacyFirewall;
  expect(sent.mode).toBe('block');
  expect(Object.values(sent.categories).every((action) => action === 'block')).toBe(true);
  expect(sent.onGuardFailure).toBe('fail_open');
  expect(sent.ruleActions).toEqual({ 'catalog-github-pat': 'log_only' });
  expect(sent.disabledRules).toEqual(['pii-email']);
  await expect(card.getByTestId('privacy-unsaved')).toContainText('No unsaved changes.');
});

test('the change list names each edit, and Discard clears every draft', async ({ page }) => {
  const patches = await mockSaveApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  const list = card.getByTestId('privacy-change-list');
  await modes.getByRole('radio', { name: /^Redact/ }).click();
  await card.getByRole('button', { name: 'Customize per type' }).click();
  await card.getByRole('radiogroup', { name: 'Email' }).getByRole('radio', { name: 'Block' }).click();
  await card.getByLabel('If checking fails').selectOption('fail_open');
  await openTab(page, 'Rules');
  await card.getByLabel('Action for catalog-github-pat').selectOption('block');
  await card.getByLabel('Action for pii-email').selectOption('off');
  await card.getByLabel('Text to allow').fill('hello@example.com');
  await card.getByRole('button', { name: 'Add to always allow list' }).click();

  await expect(list.locator('li')).toHaveText([
    'Mode: Log only -> Redact',
    'Email: Log only -> Block',
    'If checking fails: Stop the request -> Send it anyway',
    '2 rule actions',
    'Always allow: 1 added'
  ]);
  await expect(card.getByTestId('privacy-unsaved')).toContainText('6 unsaved changes.');

  await card.getByRole('button', { name: 'Discard changes' }).click();
  await expect(card.getByTestId('privacy-unsaved')).toContainText('No unsaved changes.');
  await expect(list).toHaveCount(0);
  await openTab(page, 'Policy');
  await expect(modes.getByRole('radio', { name: /^Log only/ })).toHaveAttribute('aria-checked', 'true');
  await expect(card.getByLabel('If checking fails')).toHaveValue('fail_closed');
  expect(patches).toHaveLength(0);
});

test('a failed save keeps the drafts and shows the error', async ({ page }) => {
  const patches = await mockSaveApi(page, { rejectPatch: true });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const modes = card.getByRole('radiogroup', { name: 'Firewall mode' });
  await modes.getByRole('radio', { name: /^Redact/ }).click();
  await card.getByRole('button', SAVE).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Enable Redact mode' }).click();
  await expect.poll(() => patches.length).toBe(1);
  await expect(card.getByTestId('privacy-save-error')).toContainText('unknown action');
  await expect(modes.getByRole('radio', { name: /^Redact/ })).toHaveAttribute('aria-checked', 'true');
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');
});

test('the browser warns before unload only while there are unsaved changes', async ({ page }) => {
  await mockSaveApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  // True when a beforeunload handler asks the browser to warn.
  const warns = () =>
    page.evaluate(() => {
      const event = new Event('beforeunload', { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    });
  expect(await warns()).toBe(false);
  await card.getByLabel('If checking fails').selectOption('fail_open');
  await expect.poll(warns).toBe(true);
  await card.getByRole('button', { name: 'Discard changes' }).click();
  await expect.poll(warns).toBe(false);
});

test('leaving the page with unsaved changes asks first', async ({ page }) => {
  await mockSaveApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByLabel('If checking fails').selectOption('fail_open');
  await openTab(page, 'Rules');
  await expect(page).toHaveURL(/#rules$/);

  const nav = page.getByRole('navigation').getByRole('link', { name: 'Settings' }).first();
  await nav.click();
  const dialog = page.getByRole('dialog', { name: 'Leave without saving?' });
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: 'Stay' }).click();
  await expect(page).toHaveURL(/\/dashboard\/privacy#rules$/);
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');

  await nav.click();
  await page.getByRole('dialog').getByRole('button', { name: 'Leave without saving' }).click();
  await expect(page).toHaveURL(/\/dashboard\/settings/);
});

test('a failed save keeps a per-type draft', async ({ page }) => {
  const patches = await mockSaveApi(page, { rejectPatch: true });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await card.getByRole('button', { name: 'Customize per type' }).click();
  const email = card.getByRole('radiogroup', { name: 'Email' });
  await email.getByRole('radio', { name: 'Block' }).click();
  await card.getByRole('button', SAVE).click();
  await expect.poll(() => patches.length).toBe(1);
  await expect(card.getByTestId('privacy-save-error')).toContainText('unknown action');
  await expect(email.getByRole('radio', { name: 'Block' })).toHaveAttribute('aria-checked', 'true');
  await expect(card.getByTestId('privacy-unsaved')).toContainText('1 unsaved change.');
});

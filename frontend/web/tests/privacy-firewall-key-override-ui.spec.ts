import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, DEFAULT_CATEGORIES, mockApi } from './privacy-firewall-helpers';

type Override = Record<string, unknown> | null;

const LONG_NAME = 'Team shared key for the data platform squad, staging and production fallback';

/** Stateful keys stub: PUT stores the posted privacyPolicy (null clears, omitted keeps). */
async function mockKeysApi(page: Page, options: { reject?: boolean; initial?: Override } = {}) {
  await mockApi(page);
  const state = { privacyPolicy: options.initial ?? (null as Override), puts: [] as Array<Record<string, unknown>> };
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path === '/api/settings' && request.method() === 'GET') {
      return route.fulfill({
        json: {
          fallbackStrategy: 'fallback',
          mitmSudoConfigured: false,
          privacyFirewall: {
            mode: 'redact',
            categories: { ...DEFAULT_CATEGORIES, email: 'redact', nik: 'block' }
          }
        }
      });
    }
    if (path === '/api/keys' && request.method() === 'GET') {
      return route.fulfill({
        json: {
          apiKeys: [
            {
              id: 'key-1',
              name: LONG_NAME,
              machineId: null,
              isActive: true,
              createdAt: '2026-12-01T00:00:00Z',
              accessRestricted: false,
              accessAllow: null,
              privacyPolicy: state.privacyPolicy
            }
          ]
        }
      });
    }
    if (path === '/api/keys/key-1' && request.method() === 'PUT') {
      const body = request.postDataJSON() as Record<string, unknown>;
      state.puts.push(body);
      if (options.reject) {
        return route.fulfill({
          status: 400,
          json: { error: 'invalid privacy policy', ruleId: null, field: 'disabledRules', reason: 'unknown rule id' }
        });
      }
      if ('privacyPolicy' in body) state.privacyPolicy = body.privacyPolicy as Override;
      return route.fulfill({ json: { apiKey: { id: 'key-1', name: LONG_NAME } } });
    }
    return route.fallback();
  });
  return state;
}

async function openModal(page: Page) {
  await page.goto('/dashboard/keys');
  await page.getByRole('button', { name: /^Limits for / }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  return dialog;
}

test('set an override, save, reload, then switch back to global clears it', async ({ page }) => {
  const state = await mockKeysApi(page);
  let dialog = await openModal(page);
  await expect(dialog.getByText('Currently: Redact, blocks nik.')).toBeVisible();
  await expect(dialog.getByRole('radio', { name: /Use global policy/ })).toBeChecked();
  await expect(dialog.getByTestId('key-privacy-override')).toHaveCount(0);

  await dialog.getByRole('radio', { name: /Override for this key/ }).check();
  await expect(dialog.getByText('Block (locked)')).toBeVisible();
  await dialog.getByLabel('Mode').selectOption('log_only');
  await dialog.getByLabel('If a safety check fails').selectOption('fail_open');
  await dialog.getByLabel('Email').selectOption('block');
  await dialog.getByLabel('Disabled rules for this key').last().fill('routrix-known-credential');
  await dialog.getByRole('button', { name: 'Disable rule' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Credential rules cannot be disabled');
  await dialog.getByLabel('Disabled rules for this key').last().fill('catalog-slack-bot-token');
  await dialog.getByRole('button', { name: 'Disable rule' }).click();
  await expect(dialog.getByRole('button', { name: 'Enable catalog-slack-bot-token again' })).toBeVisible();

  await dialog.getByRole('button', { name: 'Save limits' }).click();
  await expect(dialog).toHaveCount(0);
  expect(state.puts).toHaveLength(1);
  expect(state.puts[0].privacyPolicy).toMatchObject({
    mode: 'log_only',
    onGuardFailure: 'fail_open',
    disabledRules: ['catalog-slack-bot-token'],
    categories: { credential: 'block', email: 'block', nik: 'block' }
  });
  expect(Object.keys(state.puts[0].privacyPolicy as object)).not.toContain('allowlist');
  expect(Object.keys(state.puts[0].privacyPolicy as object)).not.toContain('customRules');

  await page.reload();
  dialog = await openModal(page);
  await expect(dialog.getByRole('radio', { name: /Override for this key/ })).toBeChecked();
  await expect(dialog.getByLabel('Mode')).toHaveValue('log_only');
  await expect(dialog.getByLabel('If a safety check fails')).toHaveValue('fail_open');
  await expect(dialog.getByLabel('Email')).toHaveValue('block');

  await dialog.getByRole('radio', { name: /Use global policy/ }).check();
  await dialog.getByRole('button', { name: 'Save limits' }).click();
  await expect(dialog).toHaveCount(0);
  expect(state.puts[1].privacyPolicy).toBeNull();
  expect(state.privacyPolicy).toBeNull();
});

test('keeping the global policy leaves privacyPolicy out of the request', async ({ page }) => {
  const state = await mockKeysApi(page);
  const dialog = await openModal(page);
  await dialog.getByRole('button', { name: 'Save limits' }).click();
  await expect(dialog).toHaveCount(0);
  expect('privacyPolicy' in state.puts[0]).toBe(false);
});

test('a server 400 shows inline without echoing the typed rule id', async ({ page }) => {
  await mockKeysApi(page, { reject: true });
  const dialog = await openModal(page);
  await dialog.getByRole('radio', { name: /Override for this key/ }).check();
  await dialog.getByLabel('Disabled rules for this key').last().fill('catalog-secret-typed-value');
  await dialog.getByRole('button', { name: 'Disable rule' }).click();
  await dialog.getByRole('button', { name: 'Save limits' }).click();
  const alert = dialog.getByRole('alert');
  await expect(alert).toContainText('unknown rule id');
  await expect(alert).not.toContainText('catalog-secret-typed-value');
  await expect(dialog).toBeVisible();
});

for (const width of [375, 1440]) {
  test(`override form fits at ${width}px with a long key name`, async ({ page }) => {
    await mockKeysApi(page, {
      initial: {
        mode: 'redact',
        disabledRules: ['catalog-hashicorp-terraform-cloud-workspace-token-v2-legacy', 'catalog-generic-api-key']
      }
    });
    await page.setViewportSize({ width, height: 900 });
    const dialog = await openModal(page);
    await expect(dialog.getByTestId('key-privacy-override')).toBeVisible();
    await assertNoHorizontalOverflow(page, width);
  });
}

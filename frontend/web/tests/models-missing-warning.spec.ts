import { expect, test, type Page } from '@playwright/test';

async function mockModelsApi(
  page: Page,
  options: { failModels?: boolean } = {}
) {
  await page.route('**/api/**', async (route) => {
    const req = route.request();
    const pathname = new URL(req.url()).pathname;

    if (pathname === '/api/auth/session') {
      return route.fulfill({ json: { csrfToken: 'test-csrf-token', requireLogin: false } });
    }
    if (pathname === '/api/auth/csrf') {
      return route.fulfill({ json: { csrfToken: 'test-csrf-token' } });
    }
    if (pathname === '/api/settings/require-login') {
      return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
    }
    if (pathname === '/api/health') return route.fulfill({ status: 204 });

    if (pathname === '/api/models' && req.method() === 'GET') {
      if (options.failModels) {
        return route.fulfill({ status: 500, json: { error: 'models unavailable' } });
      }
      return route.fulfill({
        json: {
          models: ['openai/gpt-4.1', 'claude/claude-sonnet-4'],
          aliases: {
            'openai/gpt-4.1': 'openai/gpt-4.1',
            'valid-alias': 'valid-combo',
            'custom-alias': 'acme/legacy-custom',
            'broken-alias': 'openai/deleted-model'
          },
          customModels: [
            {
              rawId: 'legacy-custom',
              scopedId: 'acme/legacy-custom',
              providerAlias: 'acme',
              providerName: 'Acme',
              prefix: 'acme'
            }
          ]
        }
      });
    }

    if (pathname === '/api/combos' && req.method() === 'GET') {
      return route.fulfill({
        json: {
          combos: [
            {
              id: 'combo-valid',
              name: 'valid-combo',
              kind: 'fallback',
              models: ['openai/gpt-4.1', 'acme/legacy-custom', 'valid-alias']
            },
            {
              id: 'combo-broken',
              name: 'broken-combo',
              kind: 'fallback',
              models: ['openai/gpt-4.1', 'openai/deleted-model']
            }
          ]
        }
      });
    }

    return route.fulfill({ json: {} });
  });
}

test('shows missing-model warnings in Combo and Alias rows and detail modals without blocking save', async ({
  page
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mockModelsApi(page);
  await page.goto('/dashboard/models');

  // Valid combo (registered model + customModels.scopedId + alias) has no warning.
  const validComboRow = page.locator('[data-combo-row="valid-combo"]');
  await expect(validComboRow).toBeVisible();
  await expect(validComboRow.locator('.combo-missing-badge')).toHaveCount(0);
  await expect(validComboRow.locator('.combo-model-chip.is-missing')).toHaveCount(0);

  // Broken combo has warning badge and highlighted missing chip.
  const brokenComboRow = page.locator('[data-combo-row="broken-combo"]');
  await expect(brokenComboRow).toBeVisible();
  await expect(brokenComboRow.locator('.combo-missing-badge')).toContainText('1 missing');
  await expect(brokenComboRow.locator('.combo-model-chip.is-missing')).toContainText(
    'openai/deleted-model'
  );

  // Opening Edit Combo modal shows inline warning for deleted model and keeps Save enabled.
  await brokenComboRow.getByRole('button', { name: 'Edit broken-combo' }).click();
  const comboDialog = page.getByRole('dialog', { name: 'Edit Combo' });
  await expect(comboDialog).toBeVisible();
  const missingDraftRow = comboDialog.locator('.combo-draft-row.is-missing');
  await expect(missingDraftRow).toHaveCount(1);
  await expect(missingDraftRow).toContainText('openai/deleted-model');
  await expect(missingDraftRow).toContainText('Not in registered models');
  await expect(comboDialog.getByRole('button', { name: 'Save' })).toBeEnabled();
  await comboDialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(comboDialog).toHaveCount(0);

  // Switch to Model Alias tab.
  await page.getByRole('tab', { name: /Model Alias/ }).click();

  const validAliasRow = page.locator('[data-alias-row="valid-alias"]');
  const customAliasRow = page.locator('[data-alias-row="custom-alias"]');
  const brokenAliasRow = page.locator('[data-alias-row="broken-alias"]');
  await expect(validAliasRow).toBeVisible();
  await expect(validAliasRow.locator('.combo-missing-badge')).toHaveCount(0);
  await expect(customAliasRow.locator('.combo-missing-badge')).toHaveCount(0);
  await expect(brokenAliasRow.locator('.combo-missing-badge')).toContainText('Missing target');
  await expect(brokenAliasRow.locator('.combo-model-chip.is-missing')).toContainText(
    'openai/deleted-model'
  );

  // Opening Edit Model Alias modal shows inline warning and keeps Save Alias enabled.
  await brokenAliasRow.getByRole('button', { name: 'Edit broken-alias' }).click();
  const aliasDialog = page.getByRole('dialog', { name: 'Edit Model Alias' });
  await expect(aliasDialog).toBeVisible();
  await expect(aliasDialog.locator('.inline-missing-warn')).toContainText(
    'Not in registered models'
  );
  await expect(aliasDialog.getByRole('button', { name: 'Save Alias' })).toBeEnabled();
  await aliasDialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(aliasDialog).toHaveCount(0);

  // Mobile width (375px): no horizontal overflow.
  await page.setViewportSize({ width: 375, height: 812 });
  const hasOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth
  );
  expect(hasOverflow).toBe(false);
});

test('suppresses false missing-model warnings when /api/models fails to load', async ({ page }) => {
  await mockModelsApi(page, { failModels: true });
  await page.goto('/dashboard/models');

  const brokenComboRow = page.locator('[data-combo-row="broken-combo"]');
  await expect(brokenComboRow).toBeVisible();
  await expect(brokenComboRow.locator('.combo-missing-badge')).toHaveCount(0);
  await expect(brokenComboRow.locator('.combo-model-chip.is-missing')).toHaveCount(0);
});

test('model picker modal expands first 2 groups by default, collapses the rest, and auto-expands on search', async ({
  page
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.route('**/api/**', async (route) => {
    const pathname = new URL(route.request().url()).pathname;
    if (pathname === '/api/auth/session') {
      return route.fulfill({ json: { csrfToken: 'test-csrf-token', requireLogin: false } });
    }
    if (pathname === '/api/auth/csrf') {
      return route.fulfill({ json: { csrfToken: 'test-csrf-token' } });
    }
    if (pathname === '/api/settings/require-login') {
      return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
    }
    if (pathname === '/api/health') return route.fulfill({ status: 204 });
    if (pathname === '/api/providers') return route.fulfill({ json: { connections: [] } });
    if (pathname === '/api/provider-nodes') return route.fulfill({ json: { nodes: [] } });
    if (pathname === '/api/combos') {
      return route.fulfill({
        json: {
          combos: [{ id: 'c1', name: 'main-combo', kind: 'fallback', models: ['openai/gpt-4o'] }]
        }
      });
    }
    if (pathname === '/api/models') {
      return route.fulfill({
        json: {
          models: [
            'openai/gpt-4o',
            'claude/claude-sonnet-4',
            'deepseek/deepseek-r1',
            'groq/llama-3.3'
          ],
          aliases: {
            'openai/gpt-4o': 'openai/gpt-4o',
            'claude/claude-sonnet-4': 'claude/claude-sonnet-4',
            'deepseek/deepseek-r1': 'deepseek/deepseek-r1',
            'groq/llama-3.3': 'groq/llama-3.3'
          },
          customModels: []
        }
      });
    }
    return route.fulfill({ json: {} });
  });

  await page.goto('/dashboard/models');

  // 1. Add Model to Combo modal.
  await page.getByRole('button', { name: 'Create Combo' }).first().click();
  await page.getByRole('button', { name: 'Add Model' }).click();
  const picker = page.getByRole('dialog', { name: 'Add Model to Combo' });
  await expect(picker).toBeVisible();

  const headers = picker.locator('.rx-picker-group-header');
  await expect(headers).toHaveCount(5);
  // First 2 groups expanded, remaining 3 collapsed.
  await expect(headers.nth(0)).toHaveAttribute('aria-expanded', 'true');
  await expect(headers.nth(1)).toHaveAttribute('aria-expanded', 'true');
  await expect(headers.nth(2)).toHaveAttribute('aria-expanded', 'false');
  await expect(headers.nth(3)).toHaveAttribute('aria-expanded', 'false');
  await expect(headers.nth(4)).toHaveAttribute('aria-expanded', 'false');

  // Collapsed group's chips are hidden until toggled open.
  const deepseekGroup = picker.locator('[data-picker-group="deepseek"]');
  await expect(deepseekGroup.locator('.rx-picker-chip')).toHaveCount(0);
  await deepseekGroup.locator('.rx-picker-group-header').click();
  await expect(deepseekGroup.locator('.rx-picker-group-header')).toHaveAttribute(
    'aria-expanded',
    'true'
  );
  await expect(deepseekGroup.getByRole('button', { name: 'deepseek/deepseek-r1' })).toBeVisible();

  // Select a model, collapse the group, and verify selected count stays visible on the header.
  await deepseekGroup.getByRole('button', { name: 'deepseek/deepseek-r1' }).click();
  await deepseekGroup.locator('.rx-picker-group-header').click();
  await expect(deepseekGroup.locator('.rx-picker-group-header')).toHaveAttribute(
    'aria-expanded',
    'false'
  );
  await expect(deepseekGroup.locator('.rx-picker-group-selected')).toContainText('1 selected');

  // Search auto-expands matching collapsed group, and clearing restores collapsed state.
  const search = picker.getByRole('searchbox', { name: 'Search combos and models' });
  await search.fill('deepseek-r1');
  await expect(deepseekGroup.getByRole('button', { name: 'deepseek/deepseek-r1' })).toBeVisible();
  await search.fill('');
  await expect(deepseekGroup.locator('.rx-picker-chip')).toHaveCount(0);

  // Mobile 375px: no horizontal overflow.
  await page.setViewportSize({ width: 375, height: 812 });
  const hasOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth
  );
  expect(hasOverflow).toBe(false);
  await page.setViewportSize({ width: 1440, height: 900 });

  await picker.getByRole('button', { name: 'Close modal' }).click();
  await page.getByRole('dialog', { name: 'Create Combo' }).getByRole('button', { name: 'Cancel' }).click();

  // 2. Select Target Model modal (Model Alias tab).
  await page.getByRole('tab', { name: /Model Alias/ }).click();
  await page.getByRole('button', { name: 'Create Alias' }).first().click();
  await page.getByRole('button', { name: 'Choose Model' }).click();
  const targetPicker = page.getByRole('dialog', { name: 'Select Target Model' });
  await expect(targetPicker).toBeVisible();
  const targetHeaders = targetPicker.locator('.rx-picker-group-header');
  await expect(targetHeaders).toHaveCount(5);
  await expect(targetHeaders.nth(0)).toHaveAttribute('aria-expanded', 'true');
  await expect(targetHeaders.nth(1)).toHaveAttribute('aria-expanded', 'true');
  await expect(targetHeaders.nth(2)).toHaveAttribute('aria-expanded', 'false');
});

import { expect, test } from '@playwright/test';
import { addAcmeRule, assertNoHorizontalOverflow, closeTry, mockRuleApi, openTab, openTry } from './privacy-firewall-helpers';

test('custom rule: add, test text highlights it, save, reload shows it', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  const state = await mockRuleApi(page);
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByRole('heading', { name: 'What to look for' })).toBeVisible();

  await openTab(page, 'Rules');
  await addAcmeRule(page);
  await expect(card.locator('[data-rule-id="acme-token"]')).toBeVisible();

  const drawer = await openTry(page);
  await drawer.getByRole('textbox', { name: 'Sample text' }).fill('key acme-12345 and <b>plain</b>');
  await drawer.getByRole('button', { name: 'Scan text' }).click();
  const output = drawer.getByTestId('privacy-test-output');
  const mark = output.locator('mark');
  await expect(mark).toHaveCount(1);
  await expect(mark).toHaveText('acme-12345');
  await expect(mark).toHaveAttribute('data-category', 'secret');
  // User text is rendered as text, never as markup.
  await expect(output).toContainText('<b>plain</b>');
  await expect(output.locator('b')).toHaveCount(0);
  await closeTry(page);

  await openTab(page, 'Rules');
  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.rules.map((r) => r.id)).toEqual(['acme-token']);
  expect(state.rules[0].keywords).toEqual(['acme']);

  await page.reload();
  await expect(page.getByRole('region', { name: 'Privacy Firewall' }).locator('[data-rule-id="acme-token"]')).toBeVisible();
  expect(errors).toEqual([]);
});

test('custom rule form blocks a short keyword and shows the server error under the rule', async ({ page }) => {
  await mockRuleApi(page, { rejectRuleId: 'acme-token' });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });

  await page.getByRole('button', { name: 'Add custom rule' }).click();
  await page.getByLabel('Rule id').fill('acme-token');
  await page.getByLabel('Keywords').fill('ab');
  await page.getByLabel('Regex', { exact: true }).fill('acme-[0-9]+');
  await page.getByRole('dialog').getByRole('button', { name: 'Add rule' }).click();
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('3 to 100 characters');

  await page.getByLabel('Keywords').fill('acme');
  await page.getByRole('dialog').getByRole('button', { name: 'Add rule' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  const row = card.locator('[data-rule-id="acme-token"]');
  await expect(row.getByRole('alert')).toContainText("custom rule 'acme-token'");
  await expect(row.getByRole('alert')).toContainText('regex does not compile');
});

test('custom rule dialog rejects a broken regex on the server and stays open', async ({ page }) => {
  const state = await mockRuleApi(page);
  await page.goto('/dashboard/privacy#rules');

  await page.getByRole('button', { name: 'Add custom rule' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Rule id').fill('acme-token');
  await dialog.getByLabel('Keywords').fill('acme');
  await dialog.getByLabel('Regex', { exact: true }).fill('acme_[');
  await dialog.getByRole('button', { name: 'Add rule' }).click();
  const regex = dialog.getByLabel('Regex', { exact: true });
  await expect(dialog.getByRole('alert')).toHaveCount(1);
  await expect(dialog.getByRole('alert')).toContainText('regex does not compile');
  await expect(regex).toHaveAttribute('aria-invalid', 'true');
  await expect(regex).toHaveAccessibleDescription(/regex does not compile/);
  await expect(dialog).toBeVisible();
  expect(state.scanBodies).toEqual([
    { text: '', rules: [expect.objectContaining({ id: 'acme-token', regex: 'acme_[' })] }
  ]);

  await dialog.getByLabel('Regex', { exact: true }).fill('acme_[0-9]+');
  await dialog.getByRole('button', { name: 'Add rule' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('[data-rule-id="acme-token"]')).toBeVisible();
});

test('settings page with rules has no horizontal overflow at 390 px', async ({ page }) => {
  await mockRuleApi(page);
  await page.goto('/dashboard/privacy#rules');
  await addAcmeRule(page);
  await openTry(page);
  await page.getByRole('textbox', { name: 'Sample text' }).fill('acme-1 '.repeat(40));
  await page.getByRole('button', { name: 'Scan text' }).click();
  await expect(page.getByTestId('privacy-test-output').locator('mark').first()).toBeVisible();
  await assertNoHorizontalOverflow(page, 390);
  await assertNoHorizontalOverflow(page, 1440);
});

import { expect, test } from '@playwright/test';
import { assertNoHorizontalOverflow, mockRuleApi, openTab } from './privacy-firewall-helpers';

// Playwright runs in Node; the web tsconfig has no Node types.
declare const Buffer: { from(text: string): never };

const RULE = {
  id: 'wz-key',
  keywords: ['wz-'],
  regex: 'wz-[0-9]+',
  category: 'secret',
  enabled: true
};

test('custom rules show 7-day counts and a dash when findings fail', async ({ page }) => {
  const state = await mockRuleApi(page);
  state.rules = [RULE];
  await page.route('**/api/privacy/findings*', (route) =>
    route.fulfill({ json: { days: 7, ruleCounts: { 'custom-wz-key': 42 } } })
  );
  await page.goto('/dashboard/privacy#rules');
  const row = page.locator('[data-rule-id="wz-key"]');
  await expect(row.getByTestId('rule-finding-count')).toHaveText('42');

  await page.unroute('**/api/privacy/findings*');
  await page.route('**/api/privacy/findings*', (route) => route.fulfill({ status: 500, json: {} }));
  await page.reload();
  await expect(row.getByTestId('rule-finding-count')).toHaveText('—');
  await expect(row).toBeVisible();
});

test('export downloads only the custom rules', async ({ page }) => {
  const state = await mockRuleApi(page);
  state.rules = [RULE];
  await page.goto('/dashboard/privacy#rules');
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Import or export custom rules' }).click();
  await page.getByRole('menuitem', { name: 'Export JSON' }).click();
  const file = await download;
  expect(file.suggestedFilename()).toMatch(/^routrix-custom-rules-\d{4}-\d{2}-\d{2}\.json$/);
  await page.goto(`file://${await file.path()}`);
  expect(JSON.parse(await page.locator('body').innerText())).toEqual({ customRules: [RULE] });
});

test('import shows per-rule errors, then saves valid rules and shows server errors', async ({ page }) => {
  const state = await mockRuleApi(page, { rejectRuleId: 'bad-regex' });
  await page.goto('/dashboard/privacy#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  const input = page.getByTestId('rules-import-file');

  await input.setInputFiles({
    name: 'rules.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify({ customRules: [RULE, { ...RULE, id: 'Bad Id' }] }))
  });
  await expect(page.getByTestId('rules-import-errors')).toContainText('Rule 2:');
  await expect(card.locator('[data-source="custom"]')).toHaveCount(0);

  await input.setInputFiles({
    name: 'rules.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify([RULE, { ...RULE, id: 'bad-regex' }]))
  });
  await expect(page.getByTestId('rules-import-notice')).toContainText('Imported 2 rules');
  await expect(card.locator('[data-source="custom"]')).toHaveCount(2);
  expect(state.patches).toHaveLength(0);

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect(card.locator('[data-rule-id="bad-regex"]').getByRole('alert')).toContainText('regex does not compile');
});

test('rules tab has no horizontal overflow at 375 px', async ({ page }) => {
  const state = await mockRuleApi(page);
  state.rules = [{ ...RULE, id: 'a-very-long-rule-id-for-the-narrow-screen-check' }];
  await page.goto('/dashboard/privacy');
  await openTab(page, 'Rules');
  await assertNoHorizontalOverflow(page, 375);
});

test('the row menu edits and deletes a custom rule, and Escape closes it', async ({ page }) => {
  const state = await mockRuleApi(page);
  state.rules = [RULE];
  await page.goto('/dashboard/privacy#rules');
  const row = page.locator('[data-rule-id="wz-key"]');
  const more = row.getByRole('button', { name: 'More for wz-key' });

  await more.click();
  await expect(row.getByRole('menuitem', { name: 'Edit rule' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(row.getByRole('menu')).toHaveCount(0);
  await expect(more).toBeFocused();

  await more.click();
  await row.getByRole('menuitem', { name: 'Edit rule' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');

  await more.click();
  await row.getByRole('menuitem', { name: 'Delete rule' }).click();
  await expect(page.locator('[data-rule-id="wz-key"]')).toHaveCount(0);
});

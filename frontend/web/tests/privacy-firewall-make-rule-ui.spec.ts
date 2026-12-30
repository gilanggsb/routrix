import { expect, test } from '@playwright/test';
import { mockRuleApi, openTry } from './privacy-firewall-helpers';

const VALUE = 'wz_live_Ab3dEf6hIj9lMn2pQr5tUv8x';

test('Make custom rule from a finding opens the dialog prefilled and saves', async ({ page }) => {
  const state = await mockRuleApi(page);
  // Later routes win: answer scans that have text, pass the empty-text rule check on.
  await page.route('**/api/privacy/scan', async (route) => {
    const body = route.request().postDataJSON() as { text: string };
    if (body.text === '') return route.fallback();
    const start = body.text.indexOf(VALUE);
    return route.fulfill({
      json: {
        findings: [
          { category: 'secret', ruleId: 'heuristic-key-shape', start, end: start + VALUE.length, action: 'redact' },
          { category: 'email', ruleId: 'pii-email', start: 0, end: 2, action: 'log_only' }
        ],
        counts: { total: 2, byCategory: {} },
        offsets: 'utf16'
      }
    });
  });
  await page.goto('/dashboard/privacy');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByRole('heading', { name: 'What to look for' })).toBeVisible();

  const drawer = await openTry(page);
  await drawer.getByRole('textbox', { name: 'Sample text' }).fill(`key ${VALUE} end`);
  await drawer.getByRole('button', { name: 'Scan text' }).click();
  // Only heuristic and catalog findings get the button.
  await expect(drawer.getByRole('button', { name: /Make custom rule/ })).toHaveCount(1);
  await drawer.getByRole('button', { name: /Make custom rule from/ }).click();
  await expect(drawer).toBeHidden();

  const dialog = page.getByRole('dialog');
  await expect(dialog.getByLabel('Rule id')).toHaveValue('wz-live-key');
  await expect(dialog.getByLabel('Keywords')).toHaveValue('wz_live_');
  const regex = dialog.getByLabel('Regex', { exact: true });
  await expect(regex).toHaveValue(/^wz_live_\[/);
  expect(await regex.inputValue()).not.toContain(VALUE);

  await dialog.getByRole('button', { name: 'Add rule' }).click();
  await expect(dialog).toHaveCount(0);
  // Make custom rule switches to the Rules tab.
  await expect(page.getByRole('tab', { name: 'Rules', exact: true })).toHaveAttribute('aria-selected', 'true');
  await expect(card.locator('[data-rule-id="wz-live-key"]')).toBeVisible();

  await card.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => state.patches.length).toBe(1);
  expect(state.rules.map((r) => r.id)).toEqual(['wz-live-key']);
  expect(JSON.stringify(state.rules)).not.toContain(VALUE);
});

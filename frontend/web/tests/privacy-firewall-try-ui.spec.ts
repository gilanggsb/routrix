import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, closeTry, mockApi, mockRuleApi, openTry, waitForPrivacyPage } from './privacy-firewall-helpers';

const PARTIAL_TEXT = /Names and addresses were not checked/;

async function mockScan(page: Page, options: { partial?: boolean; delayMs?: number } = {}) {
  await page.route('**/api/privacy/scan', async (route) => {
    const body = route.request().postDataJSON() as { text: string };
    if (body.text === '') return route.fallback();
    if (options.delayMs) await new Promise((resolve) => setTimeout(resolve, options.delayMs));
    return route.fulfill({
      json: {
        findings: [{ category: 'email', ruleId: 'pii-email', start: 0, end: 5, action: 'redact' }],
        counts: { total: 1, byCategory: {} },
        offsets: 'utf16',
        nerPartial: options.partial ?? false
      }
    });
  });
}

test('Try it opens a labelled dialog, Escape closes it and focus returns to the button', async ({ page }) => {
  await mockApi(page);
  await page.goto('/dashboard/privacy');
  await waitForPrivacyPage(page);
  await expect(page.getByRole('dialog', { name: 'Try it' })).toBeHidden();

  const opener = page.getByRole('button', { name: 'Try it', exact: true });
  await opener.focus();
  await opener.press('Enter');
  const drawer = page.getByRole('dialog', { name: 'Try it' });
  await expect(drawer).toBeVisible();
  await expect(drawer).toHaveAttribute('aria-modal', 'true');
  await expect(drawer.getByRole('textbox', { name: 'Sample text' })).toBeFocused();
  expect(await page.evaluate(() => document.body.style.overflow)).toBe('hidden');

  await page.keyboard.press('Escape');
  await expect(drawer).toBeHidden();
  await expect(opener).toBeFocused();
  expect(await page.evaluate(() => document.body.style.overflow)).not.toBe('hidden');
});

test('Tab stays inside the drawer, the Close button and the backdrop close it', async ({ page }) => {
  await mockApi(page);
  await page.goto('/dashboard/privacy');
  const drawer = await openTry(page);

  for (let i = 0; i < 6; i += 1) {
    await page.keyboard.press('Tab');
    expect(await drawer.evaluate((el) => el.contains(document.activeElement))).toBe(true);
  }
  await page.keyboard.press('Shift+Tab');
  expect(await drawer.evaluate((el) => el.contains(document.activeElement))).toBe(true);

  await drawer.getByRole('button', { name: 'Close Try it' }).click();
  await expect(drawer).toBeHidden();
  await expect(page.getByRole('button', { name: 'Try it', exact: true })).toBeFocused();

  await openTry(page);
  await page.mouse.click(20, 400);
  await expect(drawer).toBeHidden();
});

test('#test opens Policy with the drawer, and closing it sets #policy', async ({ page }) => {
  await mockApi(page);
  await page.goto('/dashboard/privacy#test');
  await expect(page.getByRole('dialog', { name: 'Try it' })).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Policy', exact: true })).toHaveAttribute('aria-selected', 'true');
  await closeTry(page);
  await expect.poll(() => new URL(page.url()).hash).toBe('#policy');

  await page.goto('/dashboard/privacy#nope');
  await expect(page.getByRole('tab', { name: 'Policy', exact: true })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('dialog', { name: 'Try it' })).toBeHidden();
});

test('partial scan banner shows in the drawer', async ({ page }) => {
  await mockRuleApi(page);
  await mockScan(page, { partial: true });
  await page.goto('/dashboard/privacy');
  const drawer = await openTry(page);
  await drawer.getByRole('textbox', { name: 'Sample text' }).fill('a@b.co hello');
  await drawer.getByRole('button', { name: 'Scan text' }).click();
  await expect(drawer.getByTestId('privacy-test-partial')).toContainText(PARTIAL_TEXT);
  await expect(drawer.getByTestId('privacy-test-output').locator('mark')).toHaveCount(1);
});

test('busy message shows while scanning and the result keeps text after close and reopen', async ({ page }) => {
  await mockRuleApi(page);
  await mockScan(page, { delayMs: 600 });
  await page.goto('/dashboard/privacy');
  const drawer = await openTry(page);
  await drawer.getByRole('textbox', { name: 'Sample text' }).fill('a@b.co hello');
  await drawer.getByRole('button', { name: 'Scan text' }).click();
  await expect(drawer.getByTestId('privacy-test-scanning')).toBeVisible();
  await expect(drawer.getByTestId('privacy-test-partial')).toHaveCount(0);
  await expect(drawer.getByTestId('privacy-test-output')).toBeVisible();

  await closeTry(page);
  const again = await openTry(page);
  await expect(again.getByRole('textbox', { name: 'Sample text' })).toHaveValue('a@b.co hello');
});

test('drawer is full width at 375 px with no page overflow', async ({ page }) => {
  await mockApi(page);
  await page.setViewportSize({ width: 375, height: 800 });
  await page.goto('/dashboard/privacy');
  const drawer = await openTry(page);
  const box = await drawer.boundingBox();
  expect(box?.width).toBe(375);
  await closeTry(page);
  await assertNoHorizontalOverflow(page, 375);
});

import { expect, test } from '@playwright/test';
import { assertNoHorizontalOverflow, mockApi, openTab } from './privacy-firewall-helpers';

test('Privacy page tabs follow the URL hash and the nav links to the page', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await mockApi(page);

  await page.goto('/dashboard/privacy');
  await expect(page.getByRole('tab', { name: 'Policy', exact: true })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByLabel('Firewall mode')).toBeVisible();

  await openTab(page, 'Rules');
  await expect.poll(() => new URL(page.url()).hash).toBe('#rules');
  await expect(page.getByRole('button', { name: 'Add custom rule' })).toBeVisible();
  await expect(page.getByLabel('Firewall mode')).toBeHidden();

  await page.goto('/dashboard/privacy#findings');
  await expect(page.getByRole('tab', { name: 'Findings', exact: true })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('tabpanel')).toBeVisible();

  await expect(page.getByRole('tab')).toHaveText(['Policy', 'Rules', 'Findings']);
  await page.getByRole('tab', { name: 'Findings', exact: true }).press('ArrowRight');
  await expect(page.getByRole('tab', { name: 'Policy', exact: true })).toHaveAttribute('aria-selected', 'true');
  expect(errors).toEqual([]);
});

test('Settings sidebar links to the Privacy page', async ({ page }) => {
  await mockApi(page);
  await page.goto('/dashboard/settings');
  await page.getByRole('navigation', { name: 'Dashboard navigation' }).getByRole('link', { name: 'Privacy' }).click();
  await expect(page).toHaveURL(/\/dashboard\/privacy$/);
  await expect(page.getByRole('tab', { name: 'Policy', exact: true })).toBeVisible();
});

test('tab bar stays inside itself at 375 px with no page overflow', async ({ page }) => {
  await mockApi(page);
  await page.setViewportSize({ width: 375, height: 800 });
  await page.goto('/dashboard/privacy');
  await expect(page.getByRole('tablist')).toBeVisible();
  const bar = await page.getByRole('tablist').evaluate((el) => ({
    scrollWidth: el.scrollWidth,
    clientWidth: el.clientWidth,
    overflowX: getComputedStyle(el).overflowX
  }));
  expect(bar.overflowX).toBe('auto');
  // Three short tabs fit at 375 px: the bar must not grow past its box.
  expect(bar.scrollWidth).toBeLessThanOrEqual(bar.clientWidth + 1);
  await assertNoHorizontalOverflow(page, 375);
});

test('Findings tab is reachable and scrolled into view at 375 px', async ({ page }) => {
  await mockApi(page);
  await page.setViewportSize({ width: 375, height: 800 });
  await page.goto('/dashboard/privacy#findings');
  const tab = page.getByRole('tab', { name: 'Findings', exact: true });
  await expect(tab).toHaveAttribute('aria-selected', 'true');
  await expect.poll(async () => {
    const bar = await page.getByRole('tablist').boundingBox();
    const box = await tab.boundingBox();
    return bar !== null && box !== null && box.x >= bar.x && box.x + box.width <= bar.x + bar.width + 1;
  }).toBe(true);

  await page.goto('/dashboard/privacy');
  await tab.click();
  await expect(tab).toHaveAttribute('aria-selected', 'true');
  await assertNoHorizontalOverflow(page, 375);
});

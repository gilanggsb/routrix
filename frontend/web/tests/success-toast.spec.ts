import { expect, test, type Page } from '@playwright/test';

const HARNESS_URL = 'http://127.0.0.1:19482/tests/error-toast-harness.html';

async function mockHarnessSession(page: Page) {
  await page.route('**/api/**', async (route) => {
    const pathname = new URL(route.request().url()).pathname;
    if (pathname === '/api/auth/session') return route.fulfill({ json: {} });
    if (pathname === '/api/settings/require-login') {
      return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
    }
    if (pathname === '/api/health') return route.fulfill({ status: 204 });
    return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
  });
}

test.describe('SuccessToast', () => {
  test('renders role="status", auto-dismisses, and stacks cleanly with ErrorToast at 1440px and 375px', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await mockHarnessSession(page);
    await page.goto(HARNESS_URL);

    await page.getByTestId('show-success-toast').click();
    const toast = page.locator('.rx-success-toast');
    await expect(toast).toBeVisible();
    await expect(toast).toHaveAttribute('role', 'status');
    await expect(toast).toContainText('Settings saved.');

    // Stacking with ErrorToast: no vertical overlap at 1440px
    await page.getByTestId('show-basic-error').click();
    const errToast = page.locator('.rx-error-toast');
    await expect(errToast).toBeVisible();
    const sBox = await toast.boundingBox();
    const eBox = await errToast.boundingBox();
    expect(sBox).not.toBeNull();
    expect(eBox).not.toBeNull();
    expect(sBox!.y + sBox!.height).toBeLessThanOrEqual(eBox!.y);

    // 375px mobile: still visible and non-overlapping
    await page.setViewportSize({ width: 375, height: 750 });
    const sMobile = await toast.boundingBox();
    const eMobile = await errToast.boundingBox();
    expect(sMobile!.y + sMobile!.height).toBeLessThanOrEqual(eMobile!.y);

    // Manual dismiss works immediately
    await toast.getByRole('button', { name: 'Dismiss notice' }).click();
    await expect(toast).toBeHidden();
    await expect(errToast).toBeVisible();

    // Auto-dismiss after short duration
    await page.getByTestId('show-short-success').click();
    await expect(toast).toBeVisible();
    await expect(toast).toBeHidden({ timeout: 2000 });
  });
});

import { expect, test } from '@playwright/test';
import { mockApi, waitForPrivacyPage } from './privacy-firewall-helpers';

test('the Playground access switch saves and shows the stored value on reopen', async ({ page }) => {
  await mockApi(page);
  let stored = false;
  const patches: unknown[] = [];
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });
    if (path !== '/api/settings') return route.fallback();
    if (request.method() === 'PATCH') {
      const body = request.postDataJSON() as { chatPrivacyAccess: boolean };
      patches.push(body);
      stored = body.chatPrivacyAccess;
    }
    return route.fulfill({ json: { chatPrivacyAccess: stored } });
  });

  await page.goto('/dashboard/privacy');
  await waitForPrivacyPage(page);
  const access = page.getByRole('switch', { name: 'Playground access' });
  await expect(access).toBeEnabled();
  await expect(access).toHaveAttribute('aria-checked', 'false');
  await expect(page.getByRole('link', { name: 'Ask in Playground' })).toHaveAttribute(
    'href',
    '/dashboard/playground'
  );

  await access.click();
  await expect(access).toHaveAttribute('aria-checked', 'true');
  await expect(access).toBeEnabled();
  expect(patches).toEqual([{ chatPrivacyAccess: true }]);

  // Changed elsewhere, then the page is opened again.
  stored = false;
  await page.reload();
  await waitForPrivacyPage(page);
  await expect(access).toHaveAttribute('aria-checked', 'false');
});

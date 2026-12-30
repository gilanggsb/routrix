import { expect, test } from '@playwright/test';
import { mockApi } from './privacy-firewall-helpers';

test('the Playground privacy access control saves and shows the stored value on reopen', async ({ page }) => {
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

  await page.goto('/dashboard/settings');
  const access = page.locator('#chat-privacy-access');
  await expect(access).toBeEnabled();
  await expect(access).toHaveValue('disabled');

  await access.selectOption('enabled');
  await expect(access).toHaveValue('enabled');
  await expect(page.locator('.rx-success-toast')).toContainText('Playground can now use the privacy tools');
  expect(patches).toEqual([{ chatPrivacyAccess: true }]);

  // Changed elsewhere, then the page is opened again.
  stored = false;
  await page.reload();
  await expect(access).toHaveValue('disabled');
});

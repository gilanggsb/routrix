import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './privacy-firewall-helpers';

async function mockRestart(page: Page, restartStatus: number) {
  await mockApi(page);
  let healthCalls = 0;
  const posts: string[] = [];
  await page.route('**/api/auth/refresh', (route) => route.fulfill({ status: 204 }));
  await page.route('**/api/auth/csrf', (route) => route.fulfill({ json: { csrfToken: 'csrf' } }));
  await page.route('**/api/system/restart', async (route) => {
    posts.push(route.request().headers()['x-routrix-reauth-password'] ?? '');
    if (restartStatus === 202) return route.fulfill({ status: 202, json: { restarting: true } });
    return route.fulfill({ status: restartStatus, json: { error: 'dashboard auth denied' } });
  });
  // The server answers, goes away for two polls, then answers again.
  await page.route('**/api/health', (route) => {
    healthCalls += 1;
    if (healthCalls >= 2 && healthCalls <= 3) return route.abort();
    return route.fulfill({ status: 204 });
  });
  return { posts };
}

test('Server card opens a confirm dialog and shows a wrong password message', async ({ page }) => {
  const { posts } = await mockRestart(page, 401);
  await page.goto('/dashboard/settings?tab=security');
  await page.getByRole('button', { name: 'Restart server' }).click();
  const dialog = page.getByRole('dialog', { name: 'Restart server' });
  await expect(dialog).toBeVisible();
  await dialog.getByLabel('Dashboard Password').fill('wrong');
  await dialog.getByRole('button', { name: 'Restart server' }).click();
  await expect(dialog.getByText('The password is incorrect.')).toBeVisible();
  // The client may retry once after a session refresh; every try carries the typed password.
  expect(posts.length).toBeGreaterThan(0);
  expect(posts.every((value) => value === 'wrong')).toBe(true);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toBeHidden();
});

test('a good password shows Restarting, waits for the server, then closes the dialog', async ({ page }) => {
  await mockRestart(page, 202);
  await page.goto('/dashboard/settings?tab=security');
  await page.getByRole('button', { name: 'Restart server' }).click();
  const dialog = page.getByRole('dialog', { name: 'Restart server' });
  await dialog.getByLabel('Dashboard Password').fill('right');
  await dialog.getByRole('button', { name: 'Restart server' }).click();
  await expect(dialog.getByRole('status')).toContainText('Restarting…');
  await expect(dialog).toBeHidden({ timeout: 20_000 });
  await expect(page.getByText('Server restarted.')).toBeVisible();
});

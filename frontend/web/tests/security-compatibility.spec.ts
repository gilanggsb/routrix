import { expect, test } from '@playwright/test';

const syntheticCredential = 'routrix-e2e-synthetic-dashboard';

test('dashboard chat is denied by default and succeeds only with the local synthetic fixture', async ({ page }) => {
  const thirdPartyRequests: string[] = [];
  const consoleOutput: string[] = [];

  page.on('request', (request) => {
    const url = new URL(request.url());
    if (url.hostname !== '127.0.0.1') thirdPartyRequests.push(request.url());
  });
  page.on('console', (message) => consoleOutput.push(message.text()));

  const direct = await page.goto('/dashboard/chat');
  expect(direct?.status()).toBe(200);
  await expect(page.getByRole('heading', { name: 'Dashboard chat' })).toBeVisible();
  await expect(page.getByRole('status')).toContainText('Authentication required');

  const credential = page.getByLabel('Synthetic dashboard credential');
  await credential.fill('wrong-synthetic-credential');
  await page.getByRole('button', { name: 'Run synthetic chat' }).click();
  await expect(page.getByRole('status')).toContainText('Access denied');
  await expect(page.locator('body')).not.toContainText('wrong-synthetic-credential');

  await credential.fill(syntheticCredential);
  await page.getByRole('button', { name: 'Run synthetic chat' }).click();
  await expect(page.getByRole('status')).toContainText('Synthetic response confirmed');
  await expect(page.getByRole('status')).toContainText('No provider was contacted');
  await expect(page.locator('body')).not.toContainText(syntheticCredential);

  await page.reload();
  await expect(page.getByRole('status')).toContainText('Authentication required');
  await expect(credential).toHaveValue('');

  expect(consoleOutput.some((entry) => entry.includes(syntheticCredential))).toBe(false);
  expect(consoleOutput.some((entry) => entry.includes('wrong-synthetic-credential'))).toBe(false);
  expect(thirdPartyRequests).toEqual([]);
});

import { expect, test } from '@playwright/test';

const syntheticCredential = 'routrix-e2e-synthetic-dashboard';

test('separately labeled fixture smoke succeeds only against the local fixture build', async ({ page }) => {
  const thirdPartyRequests: string[] = [];
  const consoleOutput: string[] = [];

  page.on('request', (request) => {
    const url = new URL(request.url());
    if (url.hostname !== '127.0.0.1') thirdPartyRequests.push(request.url());
  });
  page.on('console', (message) => consoleOutput.push(message.text()));

  const direct = await page.goto('/dashboard/fixture');
  expect(direct?.status()).toBe(200);
  await expect(page.getByRole('heading', { name: 'Dashboard fixture smoke' })).toBeVisible();
  await expect(page.getByText('never represents production authentication')).toBeVisible();
  await expect(page.getByRole('status')).toContainText('Fixture ready');
  await page.getByRole('button', { name: 'Run synthetic fixture' }).click();
  await expect(page.getByRole('status')).toContainText('Synthetic response confirmed');
  await expect(page.getByRole('status')).toContainText('No provider was contacted');
  await expect(page.locator('body')).not.toContainText(syntheticCredential);

  expect(consoleOutput.some((entry) => entry.includes(syntheticCredential))).toBe(false);
  expect(thirdPartyRequests).toEqual([]);
});

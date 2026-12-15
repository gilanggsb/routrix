import { expect, test } from '@playwright/test';

test('serves the production static frontend and deterministic 404s', async ({ page, request }) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const failedRequests: string[] = [];
  const errorResponses: string[] = [];
  const loadedScripts = new Set<string>();
  const loadedStylesheets = new Set<string>();

  page.on('console', (message) => {
    if (message.type() === 'error') consoleErrors.push(message.text());
  });
  page.on('pageerror', (error) => pageErrors.push(error.message));
  page.on('requestfailed', (failedRequest) => {
    failedRequests.push(`${failedRequest.url()}: ${failedRequest.failure()?.errorText ?? 'unknown error'}`);
  });
  page.on('response', (response) => {
    const resourceType = response.request().resourceType();

    if (response.status() >= 400) errorResponses.push(`${response.status()} ${response.url()}`);
    if (!response.ok()) return;
    if (resourceType === 'script') loadedScripts.add(response.url());
    if (resourceType === 'stylesheet') loadedStylesheets.add(response.url());
  });

  const response = await page.goto('/');

  expect(response?.status()).toBe(200);
  await expect(page.locator('html')).toHaveAttribute('data-routrix-client-ready', 'true');
  await expect.poll(() => loadedScripts.size).toBeGreaterThan(0);
  await expect.poll(() => loadedStylesheets.size).toBeGreaterThan(0);
  await expect(page).toHaveTitle('Routrix');
  await expect(page.getByRole('heading', { name: 'Routrix' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Get Started' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Providers' })).toBeVisible();
  await page.getByRole('button', { name: 'Combo Fallback' }).click();
  await expect(page.getByRole('button', { name: 'Combo Fallback' })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('img', { name: 'Routing diagram for Combo Fallback' })).toBeVisible();
  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
  expect(failedRequests).toEqual([]);
  expect(errorResponses).toEqual([]);

  const missing = await request.get('/assets/definitely-missing-foundation-e2e.js');
  expect(missing.status()).toBe(404);
  expect(await missing.text()).toBe('not found');
});

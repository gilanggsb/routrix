import { expect, test } from '@playwright/test';
import { detailPanel, detailPath, detailResponse, installDetailFixture } from './usage-details-fixture';

test('detail pagination resets to page one for each filter without unrelated requests', async ({ page }) => {
  const calls = await installDetailFixture(page);
  await page.goto('/tests/usage-harness.html');
  await page.getByRole('tab', { name: 'Details' }).click();
  const panel = detailPanel(page);
  const pages = panel.getByRole('navigation', { name: 'Request details pages' });
  await expect(panel.getByText('alpha-page-1')).toBeVisible();
  const otherCalls = () => calls.filter((call) => !call.startsWith(detailPath));
  const initialOtherCalls = [...otherCalls()];
  async function pickUtcDate(label: 'Start date (UTC)' | 'End date (UTC)', dateKey: string) {
    const [year, month] = dateKey.split('-');
    await panel.getByLabel(label).click();
    const dialog = page.getByRole('dialog', { name: 'Select UTC Date Range' });
    await dialog.getByLabel('UTC year').selectOption(String(Number(year)));
    await dialog.getByLabel('UTC month').selectOption(String(Number(month) - 1));
    await dialog.locator(`button[data-date="${dateKey}"]`).click();
    await dialog.getByRole('button', { name: 'Apply' }).click();
  }
  const applyFilters = [
    async () => panel.getByLabel('Provider').selectOption('beta'),
    async () => panel.getByLabel('Model').selectOption('model-b'),
    async () => panel.getByLabel('Status (100–599)').fill('418'),
    async () => pickUtcDate('Start date (UTC)', '2026-01-01'),
    async () => pickUtcDate('End date (UTC)', '2026-01-31')
  ];
  for (const apply of applyFilters) {
    await pages.getByRole('button', { name: 'Next' }).click();
    await expect(pages).toContainText('Page 2 of 21');
    await apply();
    await panel.getByRole('heading', { name: 'Sanitized Request Details' }).click();
    await expect(pages).toContainText('Page 1 of 21');
    expect(new URL(`http://localhost${calls.at(-1)}`).searchParams.get('page')).toBe('1');
  }
  expect(otherCalls()).toEqual(initialOtherCalls);
  await panel.getByRole('button', { name: 'Reset filters' }).click();
  await expect.poll(() => calls.at(-1)).toBe(`${detailPath}?page=1&pageSize=10`);
  expect(otherCalls()).toEqual(initialOtherCalls);
});

test('detail filters and page survive summary period changes', async ({ page }) => {
  const calls = await installDetailFixture(page);
  await page.goto('/tests/usage-harness.html');
  await page.getByRole('tab', { name: 'Details' }).click();
  const panel = detailPanel(page);
  await panel.getByLabel('Provider').selectOption('beta');
  await expect(panel.getByText('beta-page-1')).toBeVisible();
  await panel.getByRole('navigation', { name: 'Request details pages' }).getByRole('button', { name: 'Next' }).click();
  await expect(panel.getByText('beta-page-2')).toBeVisible();
  const detailCalls = calls.filter((call) => call.startsWith(detailPath));
  await page.getByRole('group', { name: 'Usage period' }).getByRole('button', { name: '7D' }).click();
  await expect.poll(() => calls.includes('/api/usage/stats?period=7d')).toBe(true);
  expect(calls.filter((call) => call.startsWith(detailPath))).toEqual(detailCalls);
  await expect(panel.getByLabel('Provider')).toHaveValue('beta');
  await expect(panel.getByText('beta-page-2')).toBeVisible();
});

test('delayed options do not block details and failure can retry independently', async ({ page }) => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  let attempts = 0;
  const calls = await installDetailFixture(page, async (route, url) => {
    if (url.pathname !== `${detailPath}/options`) return false;
    attempts++;
    if (attempts === 1) {
      await gate;
      await route.fulfill({ status: 503, json: { error: 'Unavailable' } });
    } else {
      await route.fulfill({ json: { providers: ['alpha', 'beta'], models: ['model-a'] } });
    }
    return true;
  });
  await page.goto('/tests/usage-harness.html');
  await page.getByRole('tab', { name: 'Details' }).click();
  const panel = detailPanel(page);
  await expect(panel.getByText('alpha-page-1')).toBeVisible();
  await expect(panel.getByText('Loading provider and model options…')).toBeVisible();
  const initialOther = calls.filter((call) => !call.startsWith(detailPath));
  release();
  await expect(panel.getByRole('alert')).toContainText('Request detail filters');
  await panel.getByRole('button', { name: 'Retry filter options' }).click();
  await expect(panel.getByLabel('Provider')).toBeEnabled();
  expect(attempts).toBe(2);
  expect(calls.filter((call) => !call.startsWith(detailPath))).toEqual(initialOther);
});

test('delayed details do not block options and detail failure can retry independently', async ({ page }) => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  let attempts = 0;
  const calls = await installDetailFixture(page, async (route, url) => {
    if (url.pathname !== detailPath) return false;
    attempts++;
    if (attempts === 1) {
      await gate;
      await route.fulfill({ status: 503, json: { error: 'Unavailable' } });
    } else {
      await route.fulfill({ json: detailResponse(url) });
    }
    return true;
  });
  await page.goto('/tests/usage-harness.html');
  await page.getByRole('tab', { name: 'Details' }).click();
  const panel = detailPanel(page);
  await expect(panel.getByLabel('Provider')).toBeEnabled();
  await expect(panel.getByText('Loading sanitized request details…')).toBeVisible();
  const initialOther = calls.filter((call) => !call.startsWith(detailPath));
  release();
  await expect(panel.getByRole('alert')).toContainText('Request details');
  await panel.getByRole('button', { name: 'Try again' }).click();
  await expect(panel.getByText('alpha-page-1')).toBeVisible();
  expect(attempts).toBe(2);
  expect(calls.filter((call) => !call.startsWith(detailPath))).toEqual(initialOther);
});

test('older detail page response cannot overwrite a newer filter', async ({ page }) => {
  await page.addInitScript(() => {
    const originalFetch = window.fetch;
    window.fetch = async (...args) => {
      const response = await originalFetch(...args);
      const url = new URL(response.url);
      if (url.pathname === '/api/usage/request-details' && url.searchParams.get('page') === '2') {
        const json = response.json.bind(response);
        response.json = async () => {
          const result = await json();
          // The next task runs after the awaiting application code and Svelte's update microtasks.
          setTimeout(() => document.documentElement.setAttribute('data-old-detail-processed', 'true'), 0);
          return result;
        };
      }
      return response;
    };
  });
  let release!: () => void;
  let started!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const pending = new Promise<void>((resolve) => { started = resolve; });
  await installDetailFixture(page, async (route, url) => {
    if (url.pathname !== detailPath || url.searchParams.get('page') !== '2') return false;
    started();
    await gate;
    await route.fulfill({ json: detailResponse(url) });
    return true;
  });
  await page.goto('/tests/usage-harness.html');
  await page.getByRole('tab', { name: 'Details' }).click();
  const panel = detailPanel(page);
  await expect(panel.getByText('alpha-page-1')).toBeVisible();
  await panel.getByRole('navigation', { name: 'Request details pages' }).getByRole('button', { name: 'Next' }).click();
  await pending;
  await panel.getByLabel('Provider').selectOption('beta');
  await expect(panel.getByText('beta-page-1')).toBeVisible();
  release();
  await expect(page.locator('html')).toHaveAttribute('data-old-detail-processed', 'true');
  await expect(panel.getByText('beta-page-1')).toBeVisible();
  await expect(panel.getByText('alpha-page-2')).toHaveCount(0);
});

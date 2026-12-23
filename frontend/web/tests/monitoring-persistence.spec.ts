import { expect, test, type Page } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only for owned runtime files/screenshots.
import { mkdir, readFile } from 'node:fs/promises';
// @ts-ignore Node globals are supplied by the Playwright runner.
declare const process: { env: Record<string, string | undefined> };

const baseURL = process.env.ROUTRIX_BASE_URL ?? `http://127.0.0.1:${process.env.ROUTRIX_E2E_PORT ?? '20127'}`;
const phase = process.env.ROUTRIX_MONITORING_PHASE ?? 'phase1';
const screenshotDir = process.env.ROUTRIX_SCREENSHOT_DIR ?? '';
const credentialPath = process.env.ROUTRIX_TEST_CREDENTIAL_PATH ?? '';

async function attachErrorCollectors(page: Page) {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const cspViolations: string[] = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      const text = msg.text();
      if (/Content Security Policy|CSP/i.test(text)) cspViolations.push(text);
      if (!text.startsWith('Failed to load resource: the server responded with a status of 401')) {
        consoleErrors.push(text);
      }
    }
  });
  page.on('pageerror', (err) => pageErrors.push(err.message));
  return { consoleErrors, pageErrors, cspViolations };
}

async function assertNoHorizontalOverflow(page: Page, width: number, height: number, name: string) {
  await page.setViewportSize({ width, height });
  await page.waitForTimeout(150);
  const overflow = await page.evaluate(() => {
    return document.documentElement.scrollWidth - document.documentElement.clientWidth;
  });
  expect(overflow, `${name} overflow at ${width}px`).toBeLessThanOrEqual(1);
  if (screenshotDir) {
    await mkdir(screenshotDir, { recursive: true });
    await page.screenshot({ path: `${screenshotDir}/${name}-${width}.png`, fullPage: true });
  }
}

async function login(page: Page) {
  const password = (await readFile(credentialPath, 'utf8')).trim();
  await page.goto(`${baseURL}/dashboard/settings`);
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard\/chat$/);
}

test('monitoring persistence phase verifies retention UI, SSE, restart, clear, Off, CSP, and viewports', async ({ page }) => {
  const { consoleErrors, pageErrors, cspViolations } = await attachErrorCollectors(page);
  await login(page);

  if (phase === 'phase1') {
    await page.goto(`${baseURL}/dashboard/settings`);
    const card = page.getByRole('region', { name: 'Monitoring history retention' });
    await expect(card).toBeVisible();
    await expect(card.locator('#monitoring-flush')).toHaveValue('5');
    await expect(card.locator('#monitoring-retention')).toHaveValue('24');

    // Off confirmation cancel makes no mutation.
    await card.locator('#monitoring-flush').selectOption('0');
    await card.getByRole('button', { name: 'Save retention' }).click();
    await expect(card.getByRole('button', { name: 'Confirm Off' })).toBeVisible();
    await card.getByRole('button', { name: 'Cancel Off' }).click();
    await expect(card.locator('#monitoring-flush')).toHaveValue('5');

    // Save 1m flush and 72h TTL.
    await card.locator('#monitoring-flush').selectOption('1');
    await card.locator('#monitoring-retention').selectOption('72');
    await card.getByRole('button', { name: 'Save retention' }).click();
    await expect(page.getByText('Saved monitoring retention settings.')).toBeVisible();
    await expect(card.locator('#monitoring-flush')).toHaveValue('1');
    await expect(card.locator('#monitoring-retention')).toHaveValue('72');

    // Saving General & Routing Settings must NOT overwrite Monitoring retention.
    await page.getByRole('button', { name: 'Save Settings' }).click();
    await expect(page.getByText('Saved server settings.')).toBeVisible();
    await expect(card.locator('#monitoring-flush')).toHaveValue('1');
    await expect(card.locator('#monitoring-retention')).toHaveValue('72');

    await assertNoHorizontalOverflow(page, 1440, 900, 'settings-retention');
    await assertNoHorizontalOverflow(page, 375, 812, 'settings-retention');

    // Second tab scenario: live monitoring SSE stays connected and responsive.
    const liveTab = await page.context().newPage();
    const liveErrors = await attachErrorCollectors(liveTab);
    await liveTab.goto(`${baseURL}/dashboard/live-monitoring`);
    await expect(liveTab.getByRole('heading', { name: 'Live monitoring', level: 1 })).toBeVisible();
    await expect(liveTab.locator('.stream-status.connected')).toBeVisible({ timeout: 10_000 });
    await assertNoHorizontalOverflow(liveTab, 1440, 900, 'live-monitoring-overview');
    await assertNoHorizontalOverflow(liveTab, 375, 812, 'live-monitoring-overview');
    expect(liveErrors.cspViolations).toEqual([]);
    expect(liveErrors.pageErrors).toEqual([]);
    expect(liveErrors.consoleErrors).toEqual([]);
    await liveTab.close();
  } else if (phase === 'phase2') {
    await page.goto(`${baseURL}/dashboard/settings`);
    const card = page.getByRole('region', { name: 'Monitoring history retention' });
    await expect(card).toBeVisible();
    // Policy persisted across restart.
    await expect(card.locator('#monitoring-flush')).toHaveValue('1');
    await expect(card.locator('#monitoring-retention')).toHaveValue('72');
    await expect(card).toContainText('Recent requests: 1 / 100');

    // Verify Clear cancel does not delete history.
    await card.getByRole('button', { name: 'Clear history' }).click();
    await expect(card.getByRole('button', { name: 'Confirm clear' })).toBeVisible();
    await card.getByRole('button', { name: 'Cancel' }).click();
    await expect(card).toContainText('Recent requests: 1 / 100');

    // Confirm Clear removes checkpoint and recent history.
    await card.getByRole('button', { name: 'Clear history' }).click();
    await card.getByRole('button', { name: 'Confirm clear' }).click();
    await expect(page.getByText('Monitoring history cleared.')).toBeVisible();
    await expect(card).toContainText('Recent requests: 0 / 100');

    // Verify live monitoring still loads restored -> cleared cleanly.
    await page.goto(`${baseURL}/dashboard/live-monitoring`);
    await expect(page.locator('.stream-status.connected')).toBeVisible({ timeout: 10_000 });
  } else if (phase === 'phase3') {
    await page.goto(`${baseURL}/dashboard/settings`);
    const card = page.getByRole('region', { name: 'Monitoring history retention' });
    await expect(card).toBeVisible();
    // Cleared recent history stays empty after restart.
    await expect(card).toContainText('Recent requests: 0 / 100');

    // Confirm Off saves, deletes the checkpoint row, and reports Off while live view remains active.
    await card.locator('#monitoring-flush').selectOption('0');
    await card.getByRole('button', { name: 'Save retention' }).click();
    await card.getByRole('button', { name: 'Confirm Off' }).click();
    await expect(page.getByText('Saved monitoring retention settings.')).toBeVisible();
    await expect(card.locator('.rx-badge')).toHaveText('Off');
    await expect(card).toContainText('Logical checkpoint: 0 B / 1.00 MB');

    await page.goto(`${baseURL}/dashboard/live-monitoring`);
    await expect(page.locator('.stream-status.connected')).toBeVisible({ timeout: 10_000 });
    await assertNoHorizontalOverflow(page, 1440, 900, 'live-monitoring-off');
    await assertNoHorizontalOverflow(page, 375, 812, 'live-monitoring-off');
  } else {
    throw new Error(`unknown phase: ${phase}`);
  }

  expect(cspViolations).toEqual([]);
  expect(pageErrors).toEqual([]);
  expect(consoleErrors).toEqual([]);
});

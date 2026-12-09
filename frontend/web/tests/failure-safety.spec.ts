import { chromium, test as base, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only to read the private runner value.
import { readFile } from 'node:fs/promises';

declare const process: { env: Record<string, string | undefined> };

const cdpEndpoint = process.env.ROUTRIX_CDP_ENDPOINT;

const test = base.extend<{ context: BrowserContext; page: Page }, { ownedBrowser: Browser }>({
  ownedBrowser: [async ({}, use) => {
    if (cdpEndpoint === undefined || !/^ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[A-Za-z0-9_-]+$/.test(cdpEndpoint)) {
      throw new Error('owned browser endpoint unavailable');
    }
    const browser = await chromium.connectOverCDP(cdpEndpoint, { timeout: 10_000 });
    try {
      await use(browser);
    } finally {
      await browser.close().catch(() => {});
    }
  }, { scope: 'worker' }],
  context: async ({ ownedBrowser }, use) => {
    const context = await ownedBrowser.newContext();
    try {
      await use(context);
    } finally {
      await context.close().catch(() => {});
    }
  },
  page: async ({ context }, use) => {
    const page = await context.newPage();
    try {
      await use(page);
    } finally {
      await page.close().catch(() => {});
    }
  }
});

test('runner-level safe helper failure', async ({ page }) => {
  const path = process.env.ROUTRIX_SAFETY_VALUE_PATH;
  if (path === undefined) throw new Error('runtime value unavailable');
  let value: string;
  try { value = await readFile(path, 'utf8'); } catch { throw new Error('runtime value unavailable'); }
  await page.setContent('<main>safe probe</main>');
  await safePasswordSubmit(page, value);
});

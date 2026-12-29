// TEMPORARY: diagnose why the Try it drawer does not open on CI. Remove after.
import { test } from '@playwright/test';
import { mockApi } from './privacy-firewall-helpers';

test('diag: Try it click on CI', async ({ page }) => {
  const log: string[] = [];
  page.on('pageerror', (e) => log.push(`pageerror: ${e.message}\n${e.stack}`));
  page.on('console', (m) => log.push(`console.${m.type()}: ${m.text()}`));
  await mockApi(page);
  await page.goto('/dashboard/privacy');
  await page.getByRole('tab', { name: 'Policy' }).waitFor();
  const state = () =>
    page.evaluate(() => ({
      drawers: document.querySelectorAll('.try-drawer').length,
      hidden: document.querySelector('.try-drawer')?.hasAttribute('hidden'),
      buttons: document.querySelectorAll('#privacy-try-it').length,
      overflow: document.body.style.overflow,
      hash: location.hash
    }));
  log.push(`before: ${JSON.stringify(await state())}`);
  await page.getByRole('button', { name: 'Try it', exact: true }).click();
  await page.waitForTimeout(1500);
  log.push(`after: ${JSON.stringify(await state())}`);
  console.log('DIAG\n' + log.join('\n') + '\nDIAG-END');
});

import { expect, test } from '@playwright/test';
import { BADGE_COLORS, assertNoHorizontalOverflow, mockApi, readBadgeColors, type PrivacyMode } from './privacy-firewall-helpers';

test('settings privacy mode badge colors match DESIGN.md semantics', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  const cases: Array<{ mode: PrivacyMode; label: string; tone: keyof typeof BADGE_COLORS }> = [
    { mode: 'off', label: 'Mode: Off', tone: 'neutral' },
    { mode: 'log_only', label: 'Mode: Log only', tone: 'info' },
    { mode: 'redact', label: 'Mode: Redact', tone: 'info' },
    { mode: 'block', label: 'Mode: Block', tone: 'danger' }
  ];

  for (const entry of cases) {
    await page.unrouteAll({ behavior: 'ignoreErrors' });
    await mockApi(page, { privacyMode: entry.mode });
    await page.goto('/dashboard/settings');
    await expect(page.getByRole('heading', { name: 'Privacy Firewall' })).toBeVisible();

    const badge = page
      .getByRole('region', { name: 'Privacy Firewall' })
      .locator('.security-flags .rx-badge');
    await expect(badge).toHaveText(entry.label);
    await expect(badge).not.toHaveClass(/\b(ok|redacted|off)\b/);
    expect(await readBadgeColors(badge)).toEqual(BADGE_COLORS[entry.tone]);
  }

  expect(errors).toEqual([]);
});

test('settings page has no horizontal overflow at 390 px and 1440 px', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, { privacyMode: 'block' });
  await page.goto('/dashboard/settings');
  await expect(page.getByRole('heading', { name: 'Privacy Firewall' })).toBeVisible();

  for (const width of [390, 1440]) {
    await assertNoHorizontalOverflow(page, width);
    await page.screenshot({
      path: testInfo.outputPath(`settings-privacy-${width}.png`),
      fullPage: true
    });
  }

  expect(errors).toEqual([]);
});

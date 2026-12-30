import { expect, test } from '@playwright/test';
import { BADGE_COLORS, assertNoHorizontalOverflow, mockApi, readBadgeColors } from './privacy-firewall-helpers';

test('request details show redact counts, shadow result, and a danger privacy error badge', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, {
    details: [
      {
        id: 'det-guard-error',
        timestamp: '2026-12-21T06:02:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 500,
        data: {
          privacy: {
            mode: 'redact',
            findings: { 'card:luhn': 1 },
            blocked: false,
            scanMs: 2,
            redacted: 1,
            guardError: {
              stage: 'request',
              reason: 'rescan_found_value',
              field: 'messages[*].content',
              category: 'card'
            }
          }
        }
      },
      {
        id: 'det-redacted',
        timestamp: '2026-12-21T06:01:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'redact',
            findings: { 'email:regex': 2 },
            blocked: false,
            scanMs: 2,
            redacted: 2,
            restore: { restored: 2, unresolved: 0, nearMiss: 0, restoreInvalid: 0 }
          }
        }
      },
      {
        id: 'det-shadow',
        timestamp: '2026-12-21T06:00:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'log_only',
            findings: { 'email:regex': 1 },
            blocked: false,
            scanMs: 2,
            shadow: { ok: true }
          }
        }
      }
    ]
  });

  await page.goto('/dashboard/usage?tab=details');
  await expect(page.getByRole('heading', { name: 'Sanitized Request Details' })).toBeVisible();

  const errorRow = page.locator('tbody tr', { hasText: 'det-guard-error' });
  const errorBadge = errorRow.getByText(/^privacy error/);
  await expect(errorBadge).toBeVisible();
  await expect(errorBadge).toContainText('request/rescan_found_value');
  expect(await readBadgeColors(errorBadge)).toEqual(BADGE_COLORS.danger);

  const redactedRow = page.locator('tbody tr', { hasText: 'det-redacted' });
  const redactedBadge = redactedRow.getByText('2 redacted');
  await expect(redactedBadge).toBeVisible();
  expect(await readBadgeColors(redactedBadge)).toEqual(BADGE_COLORS.info);

  const shadowRow = page.locator('tbody tr', { hasText: 'det-shadow' });
  await expect(shadowRow.locator('.privacy-badge')).toHaveCount(1);
  await expect(shadowRow.locator('.privacy-badge')).toHaveText('1 finding');
  await expect(shadowRow.locator('.privacy-badge')).toHaveAttribute('title', /Shadow check: ok/);

  for (const width of [390, 1440]) {
    await assertNoHorizontalOverflow(page, width);
    await page.screenshot({
      path: testInfo.outputPath(`usage-details-redact-${width}.png`),
      fullPage: true
    });
  }

  expect(errors).toEqual([]);
});

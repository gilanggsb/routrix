import { expect, test } from '@playwright/test';
import { BADGE_COLORS, assertNoHorizontalOverflow, mockApi, readBadgeColors } from './privacy-firewall-helpers';

test('request details privacy badges match DESIGN.md tones and fit 390 px and 1440 px', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, {
    details: [
      {
        id: 'det-blocked',
        timestamp: '2026-12-21T06:00:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 400,
        data: {
          privacy: {
            mode: 'block',
            findings: { 'credential:routrix-known-credential': 1, 'email:regex': 2, 'secret:catalog-github-pat': 1 },
            blocked: true,
            scanMs: 3
          }
        }
      },
      {
        id: 'det-logged',
        timestamp: '2026-12-21T05:59:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'log_only',
            findings: { 'email:regex': 1 },
            blocked: false,
            scanMs: 2
          }
        }
      },
      {
        id: 'det-clean',
        timestamp: '2026-12-21T05:58:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          privacy: {
            mode: 'log_only',
            findings: {},
            blocked: false,
            scanMs: 1
          }
        }
      }
    ]
  });

  await page.goto('/dashboard/usage?tab=details');
  await expect(page.getByRole('heading', { name: 'Sanitized Request Details' })).toBeVisible();

  const blockedRow = page.locator('tbody tr', { hasText: 'det-blocked' });
  const blockedBadge = blockedRow.locator('.privacy-badge');
  await expect(blockedBadge).toHaveText('Blocked · 4');
  await expect(blockedBadge).not.toHaveClass(/\b(ok|redacted|off)\b/);
  expect(await readBadgeColors(blockedBadge)).toEqual(BADGE_COLORS.danger);
  const labels = blockedRow.getByTestId('privacy-finding-labels');
  await expect(labels).toContainText('Catalog · github-pat');
  await expect(labels).toContainText('Email');
  await expect(labels).toContainText('credential:routrix-known-credential');

  const loggedRow = page.locator('tbody tr', { hasText: 'det-logged' });
  const loggedBadge = loggedRow.locator('.privacy-badge');
  await expect(loggedBadge).toHaveText('1 finding');
  await expect(loggedBadge).not.toHaveClass(/\b(ok|redacted|off)\b/);
  expect(await readBadgeColors(loggedBadge)).toEqual(BADGE_COLORS.info);

  const cleanRow = page.locator('tbody tr', { hasText: 'det-clean' });
  await expect(cleanRow).toBeVisible();
  await expect(cleanRow.locator('.privacy-badge')).toHaveCount(0);

  for (const width of [390, 1440]) {
    await assertNoHorizontalOverflow(page, width);
    await page.screenshot({
      path: testInfo.outputPath(`usage-details-privacy-${width}.png`),
      fullPage: true
    });
  }

  expect(errors).toEqual([]);
});

test('request detail without privacy object shows no privacy badge', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await mockApi(page, {
    details: [
      {
        id: 'det-no-privacy',
        timestamp: '2026-12-21T05:57:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: {
          request: { requestedModel: 'gpt-4o-mini' }
        }
      }
    ]
  });

  await page.goto('/dashboard/usage?tab=details');
  await expect(page.getByRole('heading', { name: 'Sanitized Request Details' })).toBeVisible();

  const row = page.locator('tbody tr', { hasText: 'det-no-privacy' });
  await expect(row).toBeVisible();
  await expect(row.locator('.privacy-badge')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('usage details table wrapper scrolls inside its card at 1280 px', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockApi(page, {
    details: [
      {
        id: 'det-scroll',
        timestamp: '2026-12-21T05:57:00Z',
        provider: 'openai',
        model: 'gpt-4o-mini',
        connectionId: 'conn-1',
        status: 200,
        data: { request: { requestedModel: 'gpt-4o-mini' } }
      }
    ]
  });

  await page.goto('/dashboard/usage?tab=details');
  await expect(page.locator('tbody tr', { hasText: 'det-scroll' })).toBeVisible();

  const wrap = page.locator('.details-table-wrap').first();
  await expect(wrap).toBeVisible();
  const overflowX = await wrap.evaluate((el) => getComputedStyle(el).overflowX);
  expect(overflowX).toBe('auto');
});

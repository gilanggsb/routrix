import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, mockApi } from './privacy-firewall-helpers';

function fixture(days: number) {
  const daily = Array.from({ length: days }, (_, i) => {
    const date = new Date(Date.UTC(2026, 11, 23 - (days - 1 - i)));
    const blocked = i % 7 === 0 ? 3 : 0;
    const redacted = (i * 5) % 11;
    const logOnly = (i * 3) % 7;
    return {
      day: date.toISOString().slice(0, 10),
      total: blocked + redacted + logOnly,
      blocked,
      redacted,
      logOnly
    };
  });
  return {
    days,
    totals: { total: 1284, blocked: 96, redacted: 817, logOnly: 371 },
    byCategory: [
      { category: 'secret', total: 545, blocked: 74, redacted: 411, logOnly: 60 },
      { category: 'email', total: 248, blocked: 0, redacted: 230, logOnly: 18 },
      { category: 'ip', total: 233, blocked: 0, redacted: 0, logOnly: 233 },
      { category: 'phone', total: 152, blocked: 0, redacted: 140, logOnly: 12 },
      { category: 'nik', total: 28, blocked: 22, redacted: 6, logOnly: 0 }
    ],
    topRules: [
      { ruleId: 'email', category: 'email', total: 248, blocked: 0, redacted: 248, logOnly: 0 },
      { ruleId: 'ip', category: 'ip', total: 233, blocked: 0, redacted: 0, logOnly: 233 },
      {
        ruleId: 'catalog-hashicorp-terraform-cloud-workspace-token-v2-legacy',
        category: 'secret',
        total: 9,
        blocked: 0,
        redacted: 0,
        logOnly: 9
      }
    ],
    ruleCounts: { email: 248 },
    byApiKey: [
      { apiKeyId: 'k1', name: 'Cursor laptop', deleted: false, total: 611, blocked: 0, redacted: 611, logOnly: 0 },
      {
        apiKeyId: 'k2',
        name: 'Team shared key for the data platform squad, staging and production fallback, rotate every quarter',
        deleted: false,
        total: 187,
        blocked: 0,
        redacted: 187,
        logOnly: 0
      },
      { apiKeyId: 'k3', name: 'Deleted key', deleted: true, total: 40, blocked: 40, redacted: 0, logOnly: 0 },
      { apiKeyId: null, name: 'No key / Local Chat', deleted: false, total: 84, blocked: 0, redacted: 84, logOnly: 0 }
    ],
    daily,
    heuristicPrefixes: [
      { prefix: 'wz-', count: 42, lastSeenAt: new Date(Date.now() - 2 * 3600e3).toISOString() },
      { prefix: 'svc_tok_stg_', count: 17, lastSeenAt: new Date(Date.now() - 30 * 3600e3).toISOString() }
    ]
  };
}

async function mockFindings(page: Page, requested: number[], mode: 'data' | 'empty' | 'fail-once' = 'data') {
  await mockApi(page);
  let failures = 0;
  await page.route('**/api/privacy/findings**', async (route) => {
    const days = Number(new URL(route.request().url()).searchParams.get('days'));
    requested.push(days);
    if (mode === 'fail-once' && failures < 1) {
      failures += 1;
      return route.fulfill({ status: 500, json: { error: 'findings failed' } });
    }
    if (mode === 'empty') {
      return route.fulfill({
        json: {
          ...fixture(days),
          totals: { total: 0, blocked: 0, redacted: 0, logOnly: 0 },
          byCategory: [],
          topRules: [],
          byApiKey: [],
          heuristicPrefixes: []
        }
      });
    }
    return route.fulfill({ json: fixture(days) });
  });
}

test('Findings tab renders data, switches range, and makes a rule from a prefix', async ({ page }) => {
  const requested: number[] = [];
  await mockFindings(page, requested);
  await page.goto('/dashboard/privacy#findings');

  await expect(page.getByText('1,284')).toBeVisible();
  await expect(page.getByRole('img', { name: /^Secret: 74 blocked, 411 redacted, 60 log only/ })).toBeVisible();
  await expect(page.getByRole('img', { name: 'Card: 0 findings' })).toBeVisible();
  await expect(page.getByRole('list', { name: 'Findings per rule' }).getByRole('listitem')).toHaveCount(3);
  await expect(page.getByText('No key / Local Chat').first()).toBeVisible();
  await expect(page.getByText('Deleted key')).toBeVisible();
  await expect(page.getByText('Only the prefix is stored, never the value.')).toBeVisible();

  // Top rules: widest bar is the highest count.
  const widths = await page
    .getByRole('list', { name: 'Findings per rule' })
    .locator('.fill')
    .evaluateAll((els) => els.map((el) => (el as HTMLElement).style.width));
  expect(widths[0]).toBe('100%');

  await page.getByRole('button', { name: '30 days' }).click();
  await expect.poll(() => requested).toEqual([7, 30]);
  await expect(page.getByRole('button', { name: '30 days' })).toHaveAttribute('aria-pressed', 'true');

  await page.getByRole('button', { name: 'Make custom rule from prefix svc_tok_stg_' }).click();
  await expect.poll(() => new URL(page.url()).hash).toBe('#rules');
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByLabel('Rule id')).toHaveValue('svc-tok-stg-key');
  await expect(dialog.getByLabel('Keywords')).toHaveValue('svc_tok_stg_');
  await expect(dialog.getByLabel('Regex', { exact: true })).toHaveValue(/^svc_tok_stg_/);
});

test('Findings tab shows empty and error states', async ({ page }) => {
  const requested: number[] = [];
  await mockFindings(page, requested, 'empty');
  await page.goto('/dashboard/privacy#findings');
  await expect(page.getByRole('heading', { name: 'No findings in the last 7 days' })).toBeVisible();
  await page.getByRole('button', { name: 'Go to Policy' }).click();
  await expect(page.getByRole('tab', { name: 'Policy', exact: true })).toHaveAttribute('aria-selected', 'true');
});

test('Findings tab retries after an error', async ({ page }) => {
  const requested: number[] = [];
  await mockFindings(page, requested, 'fail-once');
  await page.goto('/dashboard/privacy#findings');
  await expect(page.getByRole('alert').filter({ hasText: 'findings failed' })).toBeVisible();
  await page.getByRole('button', { name: 'Retry' }).click();
  await expect(page.getByText('1,284')).toBeVisible();
});

for (const width of [375, 1440]) {
  test(`Findings tab has no horizontal overflow at ${width} px`, async ({ page }) => {
    const requested: number[] = [];
    await mockFindings(page, requested);
    await page.goto('/dashboard/privacy#findings');
    await page.getByRole('button', { name: '90 days' }).click();
    await expect(page.getByText('1,284')).toBeVisible();
    await assertNoHorizontalOverflow(page, width);
  });
}

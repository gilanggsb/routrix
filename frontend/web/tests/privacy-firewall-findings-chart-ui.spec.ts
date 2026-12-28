import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './privacy-firewall-helpers';

/** Daily counts that add up to the totals, with one zero day. [blocked, redacted, logOnly] */
const COUNTS: Array<[number, number, number]> = [
  [1, 4, 9],
  [0, 0, 0],
  [2, 7, 3],
  [0, 12, 0],
  [0, 1, 5],
  [3, 0, 0],
  [0, 9, 2]
];

function fixture(days: number) {
  const daily = Array.from({ length: days }, (_, i) => {
    const [blocked, redacted, logOnly] = days === 7 ? COUNTS[i] : [0, i % 5, 0];
    return {
      day: new Date(Date.UTC(2026, 11, 23 - (days - 1 - i))).toISOString().slice(0, 10),
      total: blocked + redacted + logOnly,
      blocked,
      redacted,
      logOnly
    };
  });
  const sum = (key: 'blocked' | 'redacted' | 'logOnly') => daily.reduce((n, d) => n + d[key], 0);
  return {
    days,
    totals: { total: sum('blocked') + sum('redacted') + sum('logOnly'), blocked: sum('blocked'), redacted: sum('redacted'), logOnly: sum('logOnly') },
    byCategory: [{ category: 'email', total: 33, blocked: 0, redacted: 33, logOnly: 0 }],
    topRules: [{ ruleId: 'pii-email', category: 'email', total: 33, blocked: 0, redacted: 33, logOnly: 0 }],
    ruleCounts: { 'pii-email': 33 },
    byApiKey: [],
    daily,
    heuristicPrefixes: []
  };
}

async function openFindings(page: Page) {
  await mockApi(page);
  await page.route('**/api/privacy/findings**', async (route) => {
    const days = Number(new URL(route.request().url()).searchParams.get('days'));
    return route.fulfill({ json: fixture(days) });
  });
  await page.goto('/dashboard/privacy#findings');
  await expect(page.getByText('Total findings')).toBeVisible();
}

test('hover and keyboard focus show the day with three counts', async ({ page }) => {
  await openFindings(page);
  const chart = page.getByRole('group', { name: /^Findings per day by action/ });
  const days = chart.getByRole('img');
  await expect(days).toHaveCount(7);

  await days.nth(2).hover();
  const tip = page.locator('.tip');
  await expect(tip).toContainText('Dec 19');
  await expect(tip).toContainText('Blocked');
  await expect(tip).toContainText('Redacted');
  await expect(tip).toContainText('Log only');
  await expect(tip.locator('div').filter({ hasText: 'Redacted' })).toContainText('7');

  await page.mouse.move(0, 0);
  await days.first().focus();
  await expect(page.locator('.tip')).toContainText('Dec 17');
  await page.keyboard.press('ArrowRight');
  await expect(days.nth(1)).toBeFocused();
  // The zero day keeps its slot and still reports zero.
  await expect(days.nth(1)).toHaveAttribute('aria-label', 'Dec 18: 0 findings');
  await page.keyboard.press('End');
  await expect(days.nth(6)).toBeFocused();
  await expect(days.nth(0)).toHaveAttribute('tabindex', '-1');
});

test('Show as table lists the same totals as the KPI row', async ({ page }) => {
  await openFindings(page);
  const expected = fixture(7).totals;
  await page.getByRole('button', { name: 'Show as table' }).click();
  const table = page.getByRole('table', { name: 'Findings per day' });
  await expect(table.locator('tbody tr')).toHaveCount(7);
  const foot = table.locator('tfoot td');
  await expect(foot).toHaveText([
    String(expected.blocked),
    String(expected.redacted),
    String(expected.logOnly),
    String(expected.total)
  ]);
  const kpi = (label: string) => page.locator('.kpi', { hasText: label }).locator('.n');
  await expect(kpi('Total findings')).toHaveText(String(expected.total));
  await expect(kpi('Blocked')).toHaveText(String(expected.blocked));
  await expect(kpi('Redacted')).toHaveText(String(expected.redacted));
  await expect(kpi('Log only')).toHaveText(String(expected.logOnly));

  await page.getByRole('button', { name: 'Show as chart' }).click();
  await expect(table).toHaveCount(0);
});

test('clicking a top rule opens Rules with that rule found', async ({ page }) => {
  await openFindings(page);
  await page.getByRole('button', { name: 'Show rule pii-email in Rules' }).click();
  await expect.poll(() => new URL(page.url()).hash).toBe('#rules');
  const card = page.getByRole('region', { name: 'Privacy Firewall' });
  await expect(card.getByLabel('Search rules')).toHaveValue('pii-email');
  await expect(card.locator('[data-rule-key="pii-email"]')).toBeVisible();
});

test('90 days keeps one slot per day and thins the x labels', async ({ page }) => {
  await openFindings(page);
  await page.getByRole('button', { name: '90 days' }).click();
  const chart = page.getByRole('group', { name: /^Findings per day by action/ });
  await expect(chart.getByRole('img')).toHaveCount(90);
  const labels = await chart.locator('text[text-anchor="middle"]').count();
  expect(labels).toBeGreaterThan(2);
  expect(labels).toBeLessThanOrEqual(8);
  // 3 to 5 gridlines including the baseline.
  const grid = await chart.locator('line.grid').count();
  expect(grid).toBeGreaterThanOrEqual(3);
  expect(grid).toBeLessThanOrEqual(5);
});

test('the legend names the three actions and reduced motion removes the tooltip animation', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await openFindings(page);
  const legend = page.getByRole('list', { name: 'Legend' });
  await expect(legend.getByRole('listitem')).toHaveText(['Log only', 'Redacted', 'Blocked']);
  await page.getByRole('group', { name: /^Findings per day by action/ }).getByRole('img').first().hover();
  const name = await page.locator('.tip').evaluate((el) => getComputedStyle(el).animationName);
  expect(name).toBe('none');
});

for (const width of [375, 1440]) {
  test(`axis text stays 11 to 13 px at ${width} px and labels do not collide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await openFindings(page);
    await page.getByRole('button', { name: '30 days' }).click();
    const labels = page.getByRole('group', { name: /^Findings per day by action/ }).locator('text');
    await expect(labels.first()).toBeVisible();
    const size = await labels.first().evaluate((el) => parseFloat(getComputedStyle(el).fontSize));
    expect(size).toBeGreaterThanOrEqual(11);
    expect(size).toBeLessThanOrEqual(13);
    const boxes = await page.locator('text[text-anchor="middle"]').evaluateAll((els) =>
      els.map((el) => el.getBoundingClientRect()).map((r) => [r.left, r.right])
    );
    for (let i = 1; i < boxes.length; i += 1) expect(boxes[i][0]).toBeGreaterThan(boxes[i - 1][1]);
  });
}

test('an empty API key list shows a muted line', async ({ page }) => {
  await openFindings(page);
  await expect(page.getByText('No findings from API keys in this range.')).toBeVisible();
});

import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, mockApi } from './privacy-firewall-helpers';

const NOTES_URL = 'https://github.com/gilanggsb/routrix/releases/tag/v1.3.0';

async function mockUpdate(
  page: Page,
  build: Record<string, unknown>,
  answer: { status?: number; json: Record<string, unknown> }
) {
  await mockApi(page);
  const checks: string[] = [];
  await page.route('**/api/auth/csrf', (route) => route.fulfill({ json: { csrfToken: 'csrf' } }));
  await page.route('**/api/system/version', (route) => route.fulfill({ json: build }));
  await page.route('**/api/system/update/check', (route) => {
    checks.push(route.request().method());
    return route.fulfill(answer);
  });
  return { checks };
}

const card = (page: Page) => page.getByRole('region', { name: 'Updates' });

test('a release build shows the new version, its notes and the manual command', async ({ page }) => {
  const { checks } = await mockUpdate(
    page,
    { version: '1.2.0', commit: 'abc1234', channel: 'release' },
    { json: { current: '1.2.0', latest: '1.3.0', updateAvailable: true, notesUrl: NOTES_URL } }
  );
  await page.goto('/dashboard/settings?tab=security');
  await expect(card(page).getByText('Current version: 1.2.0')).toBeVisible();
  expect(checks).toEqual([]);

  await card(page).getByRole('button', { name: 'Check for updates' }).click();
  await expect(card(page).getByRole('status')).toContainText('Version 1.3.0 is available.');
  await expect(card(page).getByRole('link', { name: 'Release notes for 1.3.0' })).toHaveAttribute(
    'href',
    NOTES_URL
  );
  await expect(card(page).getByText('make update VERSION=1.3.0')).toBeVisible();
  await expect(card(page).getByRole('button', { name: 'Update now' })).toHaveCount(0);
  expect(checks).toEqual(['POST']);
  await assertNoHorizontalOverflow(page, 375);
});

test('a local build shows the latest release as information only', async ({ page }) => {
  await mockUpdate(
    page,
    { version: null, commit: '0123456789abcdef', channel: 'local' },
    { json: { current: null, latest: '1.3.0', updateAvailable: false, notesUrl: NOTES_URL } }
  );
  await page.goto('/dashboard/settings?tab=security');
  await expect(card(page).getByText('Current version: local build (0123456)')).toBeVisible();
  await card(page).getByRole('button', { name: 'Check for updates' }).click();
  await expect(card(page).getByRole('status')).toContainText('The latest release is 1.3.0.');
  await expect(card(page).getByRole('link', { name: 'Release notes for 1.3.0' })).toBeVisible();
  await expect(card(page).getByText('make update')).toHaveCount(0);
});

test('a failed check shows the reason and the button works again', async ({ page }) => {
  await mockUpdate(
    page,
    { version: '1.2.0', commit: 'abc1234', channel: 'release' },
    { status: 502, json: { error: 'Could not reach GitHub. Try again later.' } }
  );
  await page.goto('/dashboard/settings?tab=security');
  await card(page).getByRole('button', { name: 'Check for updates' }).click();
  await expect(card(page).getByRole('alert')).toHaveText('Could not reach GitHub. Try again later.');
  await expect(card(page).getByRole('button', { name: 'Check for updates' })).toBeEnabled();
});

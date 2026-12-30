import { expect, test, type Page } from '@playwright/test';
import { assertNoHorizontalOverflow, mockApi } from './privacy-firewall-helpers';

const NOTES_URL = 'https://github.com/gilanggsb/routrix/releases/tag/v1.3.0';

function helperStatus(state: string, updatedAt: number, step: string | null = null) {
  const message =
    state === 'rolled_back'
      ? 'The update failed, so the previous version and its data were restored.'
      : 'Helper text.';
  return { state, step, from: '1.2.0', to: '1.3.0', message, updatedAt };
}

const OLD = helperStatus('succeeded', 100);

interface Options {
  available?: boolean;
  /** Status answers after the request, or from page load when `requested` is set. */
  answers?: (Record<string, unknown> | 'down')[];
  requested?: boolean;
}

async function mockUpdater(page: Page, options: Options = {}) {
  await mockApi(page);
  const passwords: string[] = [];
  const answers = [...(options.answers ?? [])];
  let requested = options.requested ?? false;
  await page.route('**/api/auth/refresh', (route) => route.fulfill({ status: 204 }));
  await page.route('**/api/auth/csrf', (route) => route.fulfill({ json: { csrfToken: 'csrf' } }));
  await page.route('**/api/system/version', (route) =>
    route.fulfill({ json: { version: '1.2.0', commit: 'abc1234', channel: 'release' } })
  );
  await page.route('**/api/system/update/check', (route) =>
    route.fulfill({
      json: { current: '1.2.0', latest: '1.3.0', updateAvailable: true, notesUrl: NOTES_URL }
    })
  );
  await page.route('**/api/system/update', (route) => {
    if (route.request().method() === 'POST') {
      const password = route.request().headers()['x-routrix-reauth-password'] ?? '';
      passwords.push(password);
      if (password !== 'right') {
        return route.fulfill({ status: 401, json: { error: 'dashboard auth denied' } });
      }
      requested = true;
      return route.fulfill({ status: 202, json: { requested: true } });
    }
    if (options.available === false) {
      return route.fulfill({ json: { available: false, requested: false, status: null } });
    }
    let status: unknown = OLD;
    if (requested && answers.length > 0) {
      const next = answers.length > 1 ? answers.shift() : answers[0];
      if (next === 'down') return route.abort();
      status = next;
    }
    return route.fulfill({ json: { available: true, requested, status } });
  });
  return { passwords };
}

const card = (page: Page) => page.getByRole('region', { name: 'Updates' });

async function openUpdateDialog(page: Page) {
  await page.goto('/dashboard/settings?tab=security');
  await card(page).getByRole('button', { name: 'Check for updates' }).click();
  await card(page).getByRole('button', { name: 'Update now' }).click();
  return page.getByRole('dialog', { name: 'Update Routrix' });
}

async function confirm(page: Page, password: string) {
  const dialog = page.getByRole('dialog', { name: 'Update Routrix' });
  await dialog.getByLabel('Dashboard Password').fill(password);
  await dialog.getByRole('button', { name: 'Update now' }).click();
}

test('a wrong password stays in the dialog', async ({ page }) => {
  const { passwords } = await mockUpdater(page);
  const dialog = await openUpdateDialog(page);
  await confirm(page, 'wrong');
  await expect(dialog.getByRole('alert')).toHaveText('The password is incorrect.');
  expect(passwords.every((value) => value === 'wrong')).toBe(true);
  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
  await expect(card(page).getByRole('button', { name: 'Update now' })).toBeEnabled();
});

test('an update shows its steps, waits out the downtime and offers a reload', async ({ page }) => {
  await mockUpdater(page, {
    answers: [
      OLD,
      helperStatus('running', 101, 'download'),
      'down',
      helperStatus('running', 102, 'start'),
      helperStatus('succeeded', 103)
    ]
  });
  const dialog = await openUpdateDialog(page);
  await confirm(page, 'right');
  await expect(dialog).toBeHidden();
  await expect(card(page).getByText('Downloading the new version.')).toBeVisible();
  // Other full-page actions wait for the update.
  await expect(page.getByRole('button', { name: 'Restart server' })).toBeDisabled();
  await expect(card(page).getByText('The server is not answering')).toBeVisible();
  await expect(card(page).getByText('Updated to version 1.3.0.')).toBeVisible({ timeout: 20_000 });
  await expect(card(page).getByRole('button', { name: 'Reload page' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Restart server' })).toBeEnabled();
  await expect(card(page).getByRole('button', { name: 'Update now' })).toHaveCount(0);
});

test('page load resumes a running update and reports a rollback', async ({ page }) => {
  await mockUpdater(page, {
    requested: true,
    answers: [
      helperStatus('running', 101, 'backup'),
      helperStatus('running', 101, 'backup'),
      helperStatus('rolled_back', 102, 'rollback')
    ]
  });
  await page.goto('/dashboard/settings?tab=security');
  await expect(card(page).getByText('backing up its data')).toBeVisible();
  await expect(card(page).getByRole('alert')).toContainText('previous version', {
    timeout: 20_000
  });
  await assertNoHorizontalOverflow(page, 375);
});

test('a release build without the helper keeps the manual command', async ({ page }) => {
  await mockUpdater(page, { available: false });
  await page.goto('/dashboard/settings?tab=security');
  await card(page).getByRole('button', { name: 'Check for updates' }).click();
  await expect(card(page).getByText('make update VERSION=1.3.0')).toBeVisible();
  await expect(card(page).getByText('sudo make install-updater')).toBeVisible();
  await expect(card(page).getByRole('button', { name: 'Update now' })).toHaveCount(0);
  await assertNoHorizontalOverflow(page, 375);
});

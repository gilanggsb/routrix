import { expect, test, type Page, type Route } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only to read the owned runtime credential.
import { readFile } from 'node:fs/promises';

declare const process: { env: Record<string, string | undefined> };

let password = '';

test.beforeAll(async () => {
  const credentialPath = process.env.ROUTRIX_TEST_CREDENTIAL_PATH;
  if (credentialPath === undefined) throw new Error('owned runtime unavailable');
  password = (await readFile(credentialPath, 'utf8')).trim();
});

async function signIn(page: Page) {
  await page.goto('/dashboard/providers');
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard$/);
}

/** The markup and the live form values, which the markup does not show. */
async function expectNotInDom(page: Page, secret: string) {
  expect(await page.content()).not.toContain(secret);
  const values = await page
    .locator('input, select, textarea')
    .evaluateAll((nodes) => nodes.map((node) => (node as HTMLInputElement).value).join('\n'));
  expect(values).not.toContain(secret);
}

test('a secret header refers to a variable and its value never comes back', async ({ page }) => {
  const secret = 'e2e-team-token-value-7f3a91';
  const variable = 'E2E_TEAM_TOKEN';
  const responses: Promise<{ path: string; status: number; body: string }>[] = [];
  page.on('response', (res) => {
    const path = new URL(res.url()).pathname;
    if (!path.startsWith('/api/')) return;
    responses.push(
      res
        .text()
        .catch(() => '')
        .then((body) => ({ path, status: res.status(), body }))
    );
  });
  await signIn(page);
  const dialog = page.getByRole('dialog');
  const reauthField = dialog.getByLabel('Dashboard Password');

  await page.goto('/dashboard/providers?tab=environment');
  await page.getByRole('button', { name: 'Add variable' }).first().click();
  await page.locator('#env-name').fill(variable);
  await page.locator('#env-value').fill(secret);
  await dialog.getByRole('button', { name: 'Add variable' }).click();
  await reauthField.fill(password);
  await dialog.getByRole('button', { name: 'Add variable' }).click();
  await expect(dialog).toHaveCount(0);
  const variableRow = page.locator('.env-list .conn-row', { hasText: variable });
  await expect(variableRow).toContainText('Not used');
  await expectNotInDom(page, secret);

  await page.goto('/dashboard/providers?provider=openrouter');
  await page.getByRole('button', { name: 'Add Connection' }).first().click();
  await page.locator('#conn-name').fill('E2E Header Connection');
  await page.locator('#conn-api-key').fill('sk-e2e-header-connection');
  await dialog.getByText('Advanced', { exact: true }).click();
  await page.locator('#conn-base-url').fill('https://93.184.216.34/v1');
  await dialog.getByRole('button', { name: 'Secret header' }).click();
  await dialog.getByLabel('Header 1 name').fill('x-team-secret');
  await dialog.getByLabel('Header 1 variable').selectOption(`{{${variable}}}`);
  await dialog.getByRole('button', { name: 'Add connection' }).click();
  await reauthField.fill(password);
  await dialog.getByRole('button', { name: 'Add connection' }).click();
  await expect(dialog).toHaveCount(0);

  const row = page.locator('.conn-row', { hasText: 'E2E Header Connection' });
  await expect(row).toContainText('1 header');
  await expectNotInDom(page, secret);
  await row.getByRole('button', { name: 'More actions for E2E Header Connection' }).click();
  await row.getByRole('menuitem', { name: 'Edit' }).click();
  await expect(dialog.getByLabel('Header 1 variable')).toHaveValue(`{{${variable}}}`);
  await expectNotInDom(page, secret);
  await dialog.getByRole('button', { name: 'Cancel' }).click();

  // The variable is in use, so the server refuses the delete.
  await page.goto('/dashboard/providers?tab=environment');
  await expect(variableRow).toContainText('Used by 1');
  await variableRow.getByRole('button', { name: `Delete ${variable}` }).click();
  await reauthField.fill(password);
  await dialog.getByRole('button', { name: 'Delete variable' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('alert')).toContainText(
    `${variable} is used by E2E Header Connection. Remove it there first.`
  );
  await expect(variableRow).toBeVisible();
  await expectNotInDom(page, secret);

  const captured = await Promise.all(responses);
  expect(captured.filter((res) => res.body.includes(secret))).toEqual([]);
  // The capture saw the bodies that could carry the value.
  for (const [path, status] of [
    ['/api/provider-env', 201],
    ['/api/provider-env', 200],
    ['/api/providers', 200],
    ['/api/providers', 201],
    [`/api/provider-env/${variable}`, 409]
  ] as const) {
    expect(captured.find((res) => res.path === path && res.status === status)?.body).toBeTruthy();
  }
});

test('the models panel filters by all picked capabilities and Test all reports each row', async ({ page }) => {
  const caps: Record<string, string[]> = {
    'openrouter/alpha': ['chat', 'vision'],
    'openrouter/bravo': ['chat', 'reasoning'],
    'openrouter/charlie': ['chat', 'vision', 'reasoning'],
    'openrouter/delta': ['embedding']
  };
  const results: Record<string, boolean> = {};
  /** Test requests that wait for an answer, by model. */
  const waiting = new Map<string, Route>();

  await signIn(page);
  await page.route('**/api/providers', (route) =>
    route.fulfill({
      json: {
        connections: [
          {
            id: 'conn-models-e2e',
            provider: 'openrouter',
            authType: 'apikey',
            name: 'Models fixture',
            priority: 1,
            isActive: true,
            data: { baseUrl: 'https://93.184.216.34/v1' }
          }
        ]
      }
    })
  );
  await page.route('**/api/models', (route) =>
    route.fulfill({
      json: {
        aliases: {},
        models: Object.keys(caps),
        providerPrefixes: {},
        modelMeta: Object.fromEntries(
          Object.entries(caps).map(([model, capabilities]) => [
            model,
            {
              capabilities,
              family: 'Fixture',
              lastTest:
                model in results
                  ? { ok: results[model], at: new Date().toISOString(), error: results[model] ? '' : 'HTTP 500' }
                  : null
            }
          ])
        )
      }
    })
  );
  await page.route('**/api/dashboard/chat/completions', (route) => {
    waiting.set(route.request().postDataJSON().model, route);
  });

  async function answer(model: string, ok: boolean) {
    await expect.poll(() => waiting.has(model)).toBe(true);
    results[model] = ok;
    await waiting.get(model)!.fulfill(ok ? { json: {} } : { status: 500, json: { error: 'boom' } });
  }

  await page.goto('/dashboard/providers?provider=openrouter');
  const rows = page.locator('[data-model-row]');
  const row = (name: string) => page.locator(`[data-model-row="openrouter/${name}"]`);
  await expect(rows).toHaveCount(4);

  const filters = page.getByRole('navigation', { name: 'Filter models' });
  const vision = filters.getByRole('button', { name: 'Vision' });
  const reasoning = filters.getByRole('button', { name: 'Reasoning' });
  await vision.click();
  await expect(rows).toHaveCount(2);
  await reasoning.click();
  await expect(rows).toHaveCount(1);
  await expect(row('charlie')).toBeVisible();
  await vision.click();
  await reasoning.click();
  await expect(rows).toHaveCount(4);

  const progress = page.getByRole('progressbar', { name: 'Test all progress' });
  const summary = page.locator('.models-progress [role="status"]');
  await page.getByRole('button', { name: 'Test all' }).click();
  // Three tests run at a time, so the fourth waits.
  for (const name of ['alpha', 'bravo', 'charlie']) await expect(row(name)).toContainText('Testing');
  await expect(row('delta')).toContainText('Queued');
  await expect(progress).toHaveAttribute('max', '4');
  await expect(summary).toHaveText('Testing 0 of 4 · 0 passed, 0 failed');

  await answer('openrouter/alpha', true);
  await expect(row('alpha')).toContainText('Passed');
  await expect(row('delta')).toContainText('Testing');
  await answer('openrouter/bravo', false);
  await expect(row('bravo')).toContainText('Failed');
  await expect(summary).toHaveText('Testing 2 of 4 · 1 passed, 1 failed');
  await expect(progress).toHaveAttribute('value', '2');

  await answer('openrouter/charlie', true);
  await answer('openrouter/delta', true);
  // The run ends and the rows show the stored results.
  await expect(progress).toHaveCount(0);
  for (const name of ['alpha', 'charlie', 'delta']) await expect(row(name)).toContainText('Passed just now');
  await expect(row('bravo')).toContainText('HTTP 500');
});

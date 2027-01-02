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
  const nameInput = page.locator('#env-name');
  const submit = dialog.getByRole('button', { name: 'Add variable' });
  await nameInput.fill('1abc');
  await expect(nameInput).toHaveAttribute('aria-invalid', 'true');
  await expect(nameInput).toHaveAccessibleDescription(/start with a letter/);
  await expect(submit).toBeDisabled();
  // Lower case, spaces and dashes are rewritten while typing.
  await nameInput.fill('');
  await nameInput.pressSequentially('e2e team-token');
  await expect(nameInput).toHaveValue(variable);
  await expect(nameInput).toHaveAttribute('aria-invalid', 'false');
  await expect(submit).toBeEnabled();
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

  // Arrow keys move between the tabs, and the refusal does not follow.
  const environmentTab = page.getByRole('tab', { name: 'Environment' });
  await environmentTab.focus();
  await environmentTab.press('ArrowRight');
  const providersTab = page.getByRole('tab', { name: 'Providers' });
  await expect(providersTab).toHaveAttribute('aria-selected', 'true');
  await expect(providersTab).toBeFocused();
  await expect(page.getByRole('tabpanel', { name: 'Providers' })).toBeVisible();
  await providersTab.press('ArrowLeft');
  await expect(environmentTab).toHaveAttribute('aria-selected', 'true');
  await expect(variableRow).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);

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
    // A page load can drop the body of an earlier response, so any one of them will do.
    const seen = captured.some((res) => res.path === path && res.status === status && res.body !== '');
    expect(seen, `${path} ${status}`).toBe(true);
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
  await page.route('**/api/provider-prefix/openrouter', (route) =>
    route.fulfill({ json: { provider: 'openrouter', prefix: 'openrouter' } })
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

  // Saving the prefix reloads the page data, and the search and filters stay.
  const search = page.getByRole('searchbox', { name: 'Search models' });
  await search.fill('char');
  await vision.click();
  await page.getByRole('button', { name: 'Model prefix openrouter/, edit' }).click();
  await page.getByRole('button', { name: 'Save prefix' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(search).toHaveValue('char');
  await expect(vision).toHaveAttribute('aria-pressed', 'true');
  await expect(rows).toHaveCount(1);
  await search.fill('');
  await vision.click();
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

test('a passing connection test keeps the dashboard password for the save', async ({ page }) => {
  await signIn(page);
  await page.route('**/api/providers/validate', (route) =>
    route.fulfill(
      route.request().headers()['x-routrix-reauth-password']
        ? { json: { valid: true, status: 200 } }
        : { status: 403, json: { error: 'reauth_required' } }
    )
  );
  await page.goto('/dashboard/providers?provider=openrouter');
  await page.getByRole('button', { name: 'Add Connection' }).first().click();
  const dialog = page.getByRole('dialog');
  await page.locator('#conn-name').fill('E2E Reauth');
  await page.locator('#conn-api-key').fill('sk-e2e-reauth');
  const run = dialog.getByRole('button', { name: 'Run test' });
  await run.click();
  const field = dialog.getByLabel('Dashboard Password');
  await field.fill('typed-password');
  const passed = page.waitForResponse((res) => res.url().endsWith('/api/providers/validate'));
  await run.click();
  await passed;
  await expect(run).toBeEnabled();
  await expect(field).toHaveValue('typed-password');
});

test('only the model list scrolls, and the page is not stretched', async ({ page }) => {
  const models = Array.from({ length: 70 }, (_, i) => `openrouter/model-${String(i).padStart(2, '0')}`);
  await signIn(page);
  await page.route('**/api/models', (route) =>
    route.fulfill({ json: { aliases: {}, models, providerPrefixes: {}, modelMeta: {} } })
  );
  await page.goto('/dashboard/providers?provider=openrouter');
  await expect(page.locator('[data-model-row]')).toHaveCount(70);

  const sizes = await page.evaluate(() => {
    const list = document.querySelector('.models-list')!;
    const side = document.querySelector('.models-side')!;
    const body = document.querySelector('.models-body')!;
    list.scrollTop = 500;
    return {
      page: document.documentElement.scrollHeight,
      shell: document.querySelector('.rx-shell')!.getBoundingClientRect().height,
      viewport: window.innerHeight,
      listHidden: list.scrollHeight - list.clientHeight,
      sideScroll: side.scrollTop,
      list: list.getBoundingClientRect().height,
      body: body.getBoundingClientRect().height
    };
  });
  expect(sizes.page - sizes.shell).toBeLessThanOrEqual(1);
  expect(sizes.listHidden).toBeGreaterThan(0);
  expect(sizes.sideScroll).toBe(0);
  expect(sizes.body).toBeLessThanOrEqual(Math.min(576, sizes.viewport * 0.7) + 1);
  expect(Math.abs(sizes.body - sizes.list)).toBeLessThanOrEqual(1);
});

test('the import list search filters by model ID and keeps hidden picks', async ({ page }) => {
  await signIn(page);
  await page.route('**/api/providers', (route) =>
    route.fulfill({
      json: {
        connections: [
          {
            id: 'conn-import-e2e',
            provider: 'openrouter',
            authType: 'apikey',
            name: 'Import fixture',
            priority: 1,
            isActive: true,
            data: { baseUrl: 'https://93.184.216.34/v1' }
          }
        ]
      }
    })
  );
  await page.route('**/api/providers/conn-import-e2e/models', (route) =>
    route.fulfill({ json: { models: ['Alpha-one', 'alpha-two', 'bravo'].map((id) => ({ id })) } })
  );
  await page.goto('/dashboard/providers?provider=openrouter');
  await page.getByRole('button', { name: 'Import', exact: true }).click();

  const search = page.getByRole('searchbox', { name: 'Search new models' });
  const all = page.getByRole('checkbox', { name: 'Select all' });
  const rows = page.locator('.models-list.import .model-row');
  await expect(rows).toHaveCount(3);
  await expect(page.getByText('3 of 3')).toBeVisible();

  await search.fill('ALPHA');
  await expect(rows).toHaveCount(2);
  await expect(page.getByText('2 of 3')).toBeVisible();
  await all.uncheck();
  await expect(page.getByText('1 selected')).toBeVisible();
  await rows.first().getByRole('checkbox').check();
  await expect(page.getByText('2 selected')).toBeVisible();

  await search.fill('zzz');
  await expect(page.getByText('No models match')).toBeVisible();
  await expect(all).toBeDisabled();

  await search.fill('');
  await expect(rows.getByRole('checkbox', { checked: true })).toHaveCount(2);
  await all.check();
  await expect(page.getByRole('button', { name: 'Import 3' })).toBeVisible();
});

test('models panel click-to-select bulk delete scopes to visible rows, warns on references, and fits mobile', async ({
  page
}) => {
  const aliasMap: Record<string, string> = {
    'openrouter/openai/gpt-4.1': 'openrouter/openai/gpt-4.1',
    'openrouter/anthropic/claude-sonnet-4': 'openrouter/anthropic/claude-sonnet-4',
    'openrouter/deepseek/deepseek-r1': 'openrouter/deepseek/deepseek-r1',
    'primary-gpt': 'openrouter/openai/gpt-4.1'
  };
  let combos = [
    {
      id: 'combo-smart',
      name: 'smart-coding',
      kind: 'fallback',
      models: ['openrouter/openai/gpt-4.1', 'openrouter/anthropic/claude-sonnet-4']
    }
  ];
  let failComboRefs = false;
  const bulkRequests: Array<{ aliases: string[]; cleanupReferences: boolean }> = [];

  await signIn(page);
  await page.route('**/api/providers', (route) =>
    route.fulfill({
      json: {
        connections: [
          {
            id: 'conn-bulk-e2e',
            provider: 'openrouter',
            authType: 'apikey',
            name: 'Bulk fixture',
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
        aliases: aliasMap,
        models: [...Object.keys(aliasMap), 'openrouter/legacy-imported'],
        providerPrefixes: {},
        modelMeta: {
          'openrouter/openai/gpt-4.1': {
            family: 'GPT',
            capabilities: ['chat', 'vision'],
            lastTest: {
              ok: false,
              at: new Date().toISOString(),
              error: 'Failed · HTTP 404 model not found on upstream provider endpoint with very long error detail'
            }
          },
          'openrouter/anthropic/claude-sonnet-4': {
            family: 'Claude',
            capabilities: ['chat', 'reasoning'],
            lastTest: { ok: true, at: new Date().toISOString(), error: '' }
          },
          'openrouter/deepseek/deepseek-r1': {
            family: 'DeepSeek',
            capabilities: ['chat', 'reasoning'],
            lastTest: null
          }
        }
      }
    })
  );
  await page.route('**/api/combos', (route) => {
    if (failComboRefs) {
      return route.fulfill({ status: 500, json: { error: 'refs unavailable' } });
    }
    return route.fulfill({ json: { combos } });
  });
  await page.route('**/api/models/alias/bulk-delete', (route) => {
    const payload = route.request().postDataJSON() as {
      aliases: string[];
      cleanupReferences: boolean;
    };
    bulkRequests.push(payload);
    for (const key of payload.aliases) delete aliasMap[key];
    const removedAliases: string[] = [];
    const updatedCombos: string[] = [];
    if (payload.cleanupReferences) {
      if (payload.aliases.includes('openrouter/openai/gpt-4.1') && 'primary-gpt' in aliasMap) {
        delete aliasMap['primary-gpt'];
        removedAliases.push('primary-gpt');
      }
      combos = combos.map((combo) => {
        const nextModels = combo.models.filter((m) => !payload.aliases.includes(m));
        if (nextModels.length !== combo.models.length) updatedCombos.push(combo.name);
        return { ...combo, models: nextModels };
      });
    }
    return route.fulfill({
      json: {
        deleted: payload.aliases,
        deletedCount: payload.aliases.length,
        notFound: [],
        removedAliases,
        updatedCombos
      }
    });
  });

  await page.goto('/dashboard/providers?provider=openrouter');
  const rows = page.locator('[data-model-row]');
  await expect(rows).toHaveCount(4);

  // Default state: no checkboxes, no bottom selection bar.
  await expect(page.locator('.models-list input[type="checkbox"]')).toHaveCount(0);
  await expect(page.locator('.models-select-foot')).toHaveCount(0);

  // Long error text must not collide with the Test button.
  const noOverlap = await page.evaluate(() => {
    const row = document.querySelector('[data-model-row="openrouter/openai/gpt-4.1"]')!;
    const testText = row.querySelector('.model-test')!.getBoundingClientRect();
    const actions = row.querySelector('.model-actions')!.getBoundingClientRect();
    return testText.right <= actions.left + 1;
  });
  expect(noOverlap).toBe(true);

  // Clicking an Imported row does not enter selection mode.
  await page.locator('[data-model-row="openrouter/legacy-imported"] .model-meta').click();
  await expect(page.locator('.models-select-foot')).toHaveCount(0);

  // Clicking a selectable alias row enters selection mode and selects it.
  await page.locator('[data-model-row="openrouter/openai/gpt-4.1"] .model-meta').click();
  const foot = page.locator('.models-select-foot');
  await expect(foot).toBeVisible();
  await expect(page.locator('.models-list input[type="checkbox"]')).toHaveCount(3);
  await expect(foot).toContainText('1 selected');
  await expect(foot).toContainText('1 Imported excluded');

  // Unchecking the last selected row via row click exits selection mode.
  await page.locator('[data-model-row="openrouter/openai/gpt-4.1"] .model-meta').click();
  await expect(foot).toHaveCount(0);

  // Select two rows, then filter so only one stays visible.
  await page.locator('[data-model-row="openrouter/openai/gpt-4.1"] .model-meta').click();
  await page.locator('[data-model-row="openrouter/deepseek/deepseek-r1"] .model-meta').click();
  await expect(foot).toContainText('2 selected');

  const search = page.getByRole('searchbox', { name: 'Search models' });
  await search.fill('deepseek');
  await expect(rows).toHaveCount(1);
  await expect(foot.getByRole('button', { name: 'Delete All (1)' })).toBeVisible();

  // Confirm modal with cleanup unchecked -> sends only the visible model and cleanupReferences: false.
  await foot.getByRole('button', { name: 'Delete All (1)' }).click();
  const dialog = page.getByRole('dialog', { name: 'Remove selected models' });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('openrouter/deepseek/deepseek-r1');
  await dialog.getByRole('button', { name: 'Remove 1' }).click();
  await expect(dialog).toHaveCount(0);
  expect(bulkRequests[0]).toEqual({
    aliases: ['openrouter/deepseek/deepseek-r1'],
    cleanupReferences: false
  });

  // Clear search, select gpt-4.1 (referenced by combo smart-coding and alias primary-gpt).
  await search.fill('');
  await expect(rows).toHaveCount(3);
  await page.locator('[data-model-row="openrouter/openai/gpt-4.1"] .model-meta').click();
  await foot.getByRole('button', { name: 'Delete 1' }).click();
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('smart-coding');
  await expect(dialog).toContainText('primary-gpt');
  const cleanupBox = dialog.getByRole('checkbox');
  await expect(cleanupBox).not.toBeChecked();

  // Check cleanup and confirm -> sends cleanupReferences: true.
  await cleanupBox.check();
  await dialog.getByRole('button', { name: 'Remove 1' }).click();
  await expect(dialog).toHaveCount(0);
  expect(bulkRequests[1]).toEqual({
    aliases: ['openrouter/openai/gpt-4.1'],
    cleanupReferences: true
  });

  // Reference check failure hides warning/cleanup checkbox, still allows deleting.
  failComboRefs = true;
  await page.locator('[data-model-row="openrouter/anthropic/claude-sonnet-4"] .model-meta').click();
  await foot.getByRole('button', { name: 'Delete All (1)' }).click();
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole('checkbox')).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toHaveCount(0);

  // Mobile width (375px): no horizontal overflow.
  await page.setViewportSize({ width: 375, height: 812 });
  const hasOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth
  );
  expect(hasOverflow).toBe(false);
});

test('auto-prefix generates short unique prefixes on node creation and lets first connection customize prefix safely', async ({
  page
}) => {
  await signIn(page);
  await page.goto('/dashboard/providers?tab=nodes');

  const dialog = page.getByRole('dialog');

  // 1. Create "Kestrel Router" with blank prefix -> live preview shows kestrel/, saved as kestrel/.
  await page.getByRole('button', { name: 'OpenAI compatible' }).first().click();
  await dialog.locator('#node-name').fill('Kestrel Router');
  await dialog.locator('#node-base-url').fill('https://93.184.216.34/v1');
  await expect(dialog.locator('#node-prefix-hint')).toContainText('kestrel/');

  // Invalid prefix shows inline error and disables submit.
  await dialog.locator('#node-prefix').fill('bad/prefix');
  await expect(dialog.locator('#node-prefix')).toHaveAttribute('aria-invalid', 'true');
  await expect(dialog.getByRole('button', { name: 'Create Node' })).toBeDisabled();
  await dialog.locator('#node-prefix').fill('');
  await expect(dialog.getByRole('button', { name: 'Create Node' })).toBeEnabled();

  await dialog.getByRole('button', { name: 'Create Node' }).click();
  await expect(dialog).toHaveCount(0);

  // 2. Create "Kestrel Router Premium" with blank prefix -> live preview shows kestrel-prem/.
  await page.getByRole('button', { name: 'OpenAI compatible' }).first().click();
  await dialog.locator('#node-name').fill('Kestrel Router Premium');
  await dialog.locator('#node-base-url').fill('https://93.184.216.34/v1');
  await expect(dialog.locator('#node-prefix-hint')).toContainText('kestrel-prem/');
  await dialog.getByRole('button', { name: 'Create Node' }).click();
  await expect(dialog).toHaveCount(0);

  // Verify the saved node has prefix kestrel-prem/.
  await page.getByRole('link', { name: /Kestrel Router Premium/ }).first().click();
  await expect(page.getByRole('button', { name: 'Model prefix kestrel-prem/, edit' })).toBeVisible();

  // 3. First connection on a provider with 0 connections (groq): prefix is editable & pre-filled.
  await page.goto('/dashboard/providers?provider=groq');
  await page.getByRole('button', { name: 'Add Connection' }).first().click();
  const connPrefix = dialog.locator('#conn-prefix');
  await expect(connPrefix).not.toHaveAttribute('readonly', '');
  await expect(connPrefix).toHaveValue('groq');
  await expect(dialog.locator('#conn-prefix-hint')).toContainText('groq/');

  // Conflict (prefix "kestrel" already taken by node) keeps typed API key intact.
  await dialog.locator('#conn-name').fill('Groq Primary');
  await dialog.locator('#conn-api-key').fill('sk-groq-keep-me');
  await connPrefix.fill('kestrel');
  await dialog.getByText('Advanced', { exact: true }).click();
  await dialog.locator('#conn-base-url').fill('https://93.184.216.34/v1');
  await dialog.getByRole('button', { name: 'Add connection' }).click();
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole('alert')).toContainText('already used');
  await expect(dialog.locator('#conn-api-key')).toHaveValue('sk-groq-keep-me');

  // Valid custom prefix succeeds and updates the provider prefix.
  await connPrefix.fill('gq-fast');
  await dialog.getByRole('button', { name: 'Add connection' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Model prefix gq-fast/, edit' })).toBeVisible();

  // 4. Second connection on groq: Model prefix is read-only with link to provider page.
  await page.getByRole('button', { name: 'Add connection' }).first().click();
  await expect(dialog.locator('#conn-prefix')).toHaveAttribute('readonly', '');
  await expect(dialog.locator('#conn-prefix')).toHaveValue('gq-fast/');
  await expect(dialog.getByRole('button', { name: 'Change on the provider page' })).toBeVisible();

  // Mobile 375px inside drawer: no horizontal overflow.
  await page.setViewportSize({ width: 375, height: 812 });
  const drawerOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth
  );
  expect(drawerOverflow).toBe(false);
  await dialog.getByRole('button', { name: 'Back' }).click();
});

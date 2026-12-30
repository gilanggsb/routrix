import { test as base, chromium, expect, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only to read a private owned runtime value.
import { readFile, realpath } from 'node:fs/promises';
// @ts-ignore Node APIs are used only for bounded loopback/control transports.
import { createConnection, type Socket } from 'node:net';
// @ts-ignore Node globals are supplied by the Playwright runner.
declare const process: { env: Record<string, string | undefined> };

const origin = `http://127.0.0.1:${process.env.ROUTRIX_E2E_PORT ?? '20127'}`;
const host = '127.0.0.1';
const controlDirectory = process.env.ROUTRIX_CONTROL_DIR;
const cdpEndpoint = process.env.ROUTRIX_CDP_ENDPOINT;
const transportTimeoutMs = 10_000;

async function validatedControlDirectory() {
  if (controlDirectory === undefined) throw new Error('owned control unavailable');
  const validated = await realpath(controlDirectory).catch(() => null);
  if (validated !== controlDirectory) throw new Error('owned control unavailable');
  return validated;
}

const test = base.extend<
  { context: BrowserContext; page: Page },
  { workerMonitor: void; ownedBrowser: Browser }
>({
  workerMonitor: [async ({}, use) => {
    const validated = await validatedControlDirectory();
    const endpoint = await readFile(`${validated}/worker.endpoint`, 'utf8').catch(() => '');
    const [portLine, nonce] = endpoint.trim().split('\n');
    const monitorPort = Number(portLine);
    if (!Number.isInteger(monitorPort) || monitorPort <= 0 || !nonce) {
      throw new Error('owned worker monitor unavailable');
    }
    const socket = await new Promise<Socket>((resolvePromise, reject) => {
      const client = createConnection({ host, port: monitorPort });
      client.once('connect', () => {
        client.write(`${nonce}\n`, (error: unknown) => {
          if (error) reject(new Error('owned worker monitor failed'));
          else resolvePromise(client);
        });
      });
      client.once('error', () => reject(new Error('owned worker monitor failed')));
    });
    try {
      await use();
    } finally {
      socket.destroy();
    }
  }, { scope: 'worker', auto: true }],
  ownedBrowser: [async ({}, use) => {
    if (cdpEndpoint === undefined || !/^ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[A-Za-z0-9_-]+$/.test(cdpEndpoint)) {
      throw new Error('owned browser endpoint unavailable');
    }
    const browser = await chromium.connectOverCDP(cdpEndpoint, { timeout: transportTimeoutMs });
    try {
      await use(browser);
    } finally {
      await browser.close().catch(() => {});
    }
  }, { scope: 'worker' }],
  context: async ({ ownedBrowser }, use) => {
    const context = await ownedBrowser.newContext({ baseURL: origin });
    try {
      await use(context);
    } finally {
      await context.close().catch(() => {});
    }
  },
  page: async ({ context }, use) => {
    const page = await context.newPage();
    try {
      await use(page);
    } finally {
      await page.close().catch(() => {});
    }
  }
});

let password = '';

test.beforeAll(async () => {
  const validated = await validatedControlDirectory();
  const credentialPath = process.env.ROUTRIX_TEST_CREDENTIAL_PATH;
  if (credentialPath !== `${validated}/credential.runtime`) throw new Error('owned credential unavailable');
  password = (await readFile(credentialPath, 'utf8')).trim();
});

test('manages providers, keys, aliases, combos, proxy pools, usage, and DB export securely in Chromium', async ({ page }) => {
  const runtimeConsoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const unexpectedResponses: string[] = [];
  let allowPlaygroundNotFound = false;
  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      const text = msg.text();
      if (!text.startsWith('Failed to load resource: the server responded with a status of ')) {
        runtimeConsoleErrors.push(text);
      }
    }
  });
  page.on('response', (res) => {
    if (
      res.status() === 404 &&
      !res.url().endsWith('/favicon.ico') &&
      !(allowPlaygroundNotFound && res.url().endsWith('/api/dashboard/chat/completions'))
    ) {
      unexpectedResponses.push(`${res.status()} ${res.url()}`);
    }
  });
  page.on('pageerror', (err) => pageErrors.push(err.message));

  // Unauthenticated deep link redirects to login.
  await page.goto('/dashboard/providers');
  await expect(page).toHaveURL(/\/dashboard\/login$/);

  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard$/);
  await expect(page.getByRole('link', { name: 'Providers', exact: true })).toBeVisible();

  // Providers & Nodes: Grid -> Detail layout, SSRF validation error, and redacted credentials.
  await page.goto('/dashboard/providers');
  await expect(page.getByRole('heading', { name: 'Providers & Nodes', level: 1 })).toBeVisible();
  await page.locator('#validate-url').fill('http://169.254.169.254/latest/meta-data');
  await page.getByRole('button', { name: 'Validate Target' }).click();
  await expect(page.getByRole('alert')).toContainText(/Request rejected \(400\)/i);

  // Verify Free Tier + API Key catalog sections and "Show all" expansion button.
  await expect(page.locator('[data-provider-card="openrouter"]')).toBeVisible();
  const showAllBtn = page.getByRole('button', { name: /Show all \d+ API key providers/i });
  await expect(showAllBtn).toBeVisible();
  await expect(page.locator('[data-provider-card="glm"]')).toHaveCount(0);
  await showAllBtn.click();
  await expect(page.locator('[data-provider-card="glm"]')).toBeVisible();
  await expect(page.locator('[data-provider-card="openai-compatible"]')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Add OpenAI Compatible' })).toBeVisible();
  await expect(showAllBtn).toHaveCount(0);

  const providerSecret = 'sk-e2e-upstream-provider-secret';
  // A tile opens the add drawer on the details step, and Change keeps the typed input.
  await page.locator('[data-provider-card="openai"]').click();
  await expect(page.locator('#conn-prefix')).toHaveValue('openai/');
  await page.locator('#conn-name').fill('Typed first');
  await page.getByRole('dialog').getByRole('button', { name: 'Change', exact: true }).click();
  await expect(page.locator('[data-provider-pick="openai-compatible"]')).toHaveCount(0);
  await page.locator('[data-provider-pick="openai"]').click();
  await expect(page.locator('#conn-name')).toHaveValue('Typed first');
  await page.getByRole('dialog').getByRole('button', { name: 'Close modal' }).click();
  await page.goto('/dashboard/providers?provider=openai');
  await page.getByRole('button', { name: 'Add connection' }).first().click();

  // Verify drawer layout: no manual ID input, picked provider, folded Advanced fields, and test button.
  await expect(page.locator('#conn-id')).toHaveCount(0);
  const drawer = page.locator('.rx-modal');
  await expect(drawer.getByRole('button', { name: 'Change', exact: true })).toBeVisible();
  await expect(page.locator('#conn-base-url')).toBeHidden();
  await drawer.getByText('Advanced', { exact: true }).click();
  // The drawer slides in, so wait until it rests against the right edge.
  await expect.poll(async () => {
    const box = await drawer.boundingBox();
    return box!.x + box!.width;
  }).toBeLessThanOrEqual(page.viewportSize()!.width);
  const modalBox = await drawer.boundingBox();
  const proxyBox = await page.locator('#conn-proxy-url').boundingBox();
  const apiKeyBox = await page.locator('#conn-api-key').boundingBox();
  for (const box of [proxyBox, apiKeyBox]) {
    expect(box!.x).toBeGreaterThanOrEqual(modalBox!.x);
    expect(box!.x + box!.width).toBeLessThanOrEqual(modalBox!.x + modalBox!.width);
  }
  await page.locator('#conn-name').fill('UI OpenAI');
  await page.locator('#conn-base-url').fill('http://127.0.0.1:8080/v1');
  // Creating a variable stacks its dialog on the drawer and keeps the draft. Escape closes the top one only.
  await drawer.getByRole('button', { name: 'Create variable' }).click();
  const envDialog = page.getByRole('dialog', { name: 'Add variable' });
  await expect(envDialog.locator('#env-name')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(envDialog).toHaveCount(0);
  await expect(page.locator('#conn-name')).toHaveValue('UI OpenAI');
  await expect(drawer.getByRole('button', { name: 'Create variable' })).toBeFocused();

  await page.getByRole('button', { name: 'Run test' }).click();
  await expect(page.locator('.rx-modal').getByRole('alert')).toContainText(/Request rejected \(400\)/i);

  await page.locator('#conn-base-url').fill('https://93.184.216.34/v1');
  await page.locator('#conn-api-key').fill(providerSecret);
  await page.getByRole('dialog').getByRole('button', { name: 'Add connection' }).click();
  const connRow = page.locator('.conn-row', { hasText: 'UI OpenAI' });
  await expect(connRow).toBeVisible();
  await expect(connRow).not.toContainText(/conn-[0-9a-f]{8}-/i);
  await expect(connRow).not.toContainText('apiKey');
  await expect(page.getByLabel('Select All')).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText(providerSecret);

  // Partial edit of existing connection without re-entering apiKey preserves redacted secret.
  await connRow.getByRole('button', { name: 'More actions for UI OpenAI' }).click();
  await connRow.getByRole('menuitem', { name: 'Edit' }).click();
  await page.locator('#conn-name').fill('UI OpenAI Updated');
  await page.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
  const updatedConnRow = page.locator('.conn-row', { hasText: 'UI OpenAI Updated' });
  await expect(updatedConnRow).toContainText('UI OpenAI Updated');
  await expect(updatedConnRow.getByRole('button', { name: 'Test' })).toBeVisible();
  await expect(page.locator('body')).not.toContainText(providerSecret);

  // Moving the stored key to a new origin needs the dashboard password: wrong one first, then correct.
  const movedBaseUrl = 'https://93.184.216.35/v1';
  const dialog = page.getByRole('dialog');
  const reauthField = dialog.getByLabel('Dashboard Password');
  await updatedConnRow.getByRole('button', { name: 'More actions for UI OpenAI Updated' }).click();
  await updatedConnRow.getByRole('menuitem', { name: 'Edit' }).click();
  await page.locator('#conn-base-url').fill(movedBaseUrl);
  await expect(reauthField).toHaveCount(0);
  await page.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
  await expect(reauthField).toBeFocused();
  await expect(reauthField).toHaveAttribute('autocomplete', 'current-password');
  await expect(reauthField).toHaveAccessibleDescription(/saved API key to a new address/);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await page.setViewportSize({ width: 375, height: 812 });
  const reauthBox = await reauthField.boundingBox();
  expect(reauthBox).toBeTruthy();
  expect(reauthBox!.x).toBeGreaterThanOrEqual(0);
  expect(reauthBox!.x + reauthBox!.width).toBeLessThanOrEqual(375);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
  await page.setViewportSize({ width: 1440, height: 900 });
  await reauthField.fill('wrong-password');
  await page.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
  await expect(dialog.getByRole('alert')).toContainText('password was not accepted');
  await expect(page.locator('#conn-base-url')).toHaveValue(movedBaseUrl);
  await expect(reauthField).toHaveValue('');
  await expect(reauthField).toBeFocused();
  await reauthField.fill(password);
  await page.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
  await expect(dialog).toHaveCount(0);
  await page.reload();
  await updatedConnRow.getByRole('button', { name: 'More actions for UI OpenAI Updated' }).click();
  await updatedConnRow.getByRole('menuitem', { name: 'Edit' }).click();
  await expect(page.locator('#conn-base-url')).toHaveValue(movedBaseUrl);
  await expect(reauthField).toHaveCount(0);

  // A save error shows inside the form, keeps the input, and is gone after Cancel.
  await page.locator('#conn-base-url').fill('https://missing.invalid/v1');
  await page.locator('#conn-api-key').fill('typed-before-error');
  await page.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Could not find this host');
  await expect(page.getByRole('alert')).toHaveCount(1);
  await expect(page.locator('#conn-base-url')).toHaveValue('https://missing.invalid/v1');
  await expect(page.locator('#conn-api-key')).toHaveValue('typed-before-error');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('alert')).toHaveCount(0);

  // Models panel: manual add and remove under the provider prefix, and Import availability.
  await expect(page.getByRole('button', { name: 'Import', exact: true })).toBeEnabled();
  await page.getByRole('button', { name: 'Add ID' }).click();
  await page.locator('#provider-model-input').fill('gpt-4o-mini');
  await page.getByRole('button', { name: 'Add model' }).click();
  const addedModelRow = page.locator('[data-model-row="openai/gpt-4o-mini"]');
  await expect(addedModelRow).toContainText('Not tested');
  await expect(addedModelRow.getByTitle('Vision')).toBeVisible();
  await addedModelRow.getByRole('button', { name: 'Remove gpt-4o-mini' }).click();
  await expect(addedModelRow).toHaveCount(0);

  await page.getByRole('navigation', { name: 'Breadcrumb' }).getByRole('link', { name: /Providers/ }).click();
  await expect(page.locator('[data-provider-card="openai"]')).toContainText('1 connection');
  await expect(page.locator('[data-provider-card="openai"] .provider-row-status')).toHaveText('Not tested');

  await page.getByRole('button', { name: 'Add OpenAI Compatible' }).click();
  await expect(page.locator('#node-id')).toHaveCount(0);
  await page.locator('#node-name').fill('UI Node');
  await page.locator('#node-prefix').fill('uinode');
  await page.locator('#node-base-url').fill('https://93.184.216.34/v1');
  await page.getByRole('button', { name: 'Create Node' }).click();
  const nodeCard = page.locator('[data-provider-card^="openai-compatible-chat-"]', { hasText: 'UI Node' });
  await expect(nodeCard).toBeVisible();
  await nodeCard.click();
  // A custom node uses the same detail layout as a built-in provider.
  await expect(page.getByRole('heading', { name: 'UI Node' })).toBeVisible();
  await expect(page.locator('.detail-subtitle')).toHaveText('OpenAI compatible · Chat');
  await expect(page.locator('.detail-url')).toHaveAttribute('title', 'https://93.184.216.34/v1');
  await expect(page.getByRole('button', { name: 'Copy base URL' })).toBeVisible();
  await expect(page.locator('.detail-last-test')).toHaveText('Not tested');
  await page.setViewportSize({ width: 375, height: 812 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(page.locator('.detail-hero').getByRole('button', { name: 'Test node' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'OpenAI Compatible Details' })).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Connections' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Models' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Model prefix uinode/, edit' })).toBeVisible();

  await page.getByRole('button', { name: 'More actions for UI Node' }).click();
  await page.getByRole('menuitem', { name: 'Edit node' }).click();
  await page.locator('#node-base-url').fill('https://missing.invalid/v1');
  await page.getByRole('button', { name: 'Save Node' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Could not find this host');
  await expect(page.getByRole('alert')).toHaveCount(1);
  await expect(page.locator('#node-base-url')).toHaveValue('https://missing.invalid/v1');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('alert')).toHaveCount(0);

  // Node delete uses the same password step. The server answers are mocked, so the node stays.
  await page.route('**/api/provider-nodes/*', async (route) => {
    const sent = route.request().headers()['x-routrix-reauth-password'];
    await route.fulfill(
      sent === undefined
        ? { status: 403, json: { error: 'reauth_required' } }
        : { status: 401, json: { error: 'unauthorized' } }
    );
  });
  await page.getByRole('button', { name: 'More actions for UI Node' }).click();
  await page.getByRole('menuitem', { name: 'Delete node' }).click();
  await expect(reauthField).toBeFocused();
  await reauthField.fill('wrong-password');
  await dialog.getByRole('button', { name: 'Delete Node' }).click();
  await expect(dialog.getByRole('alert')).toContainText('password was not accepted');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Model prefix uinode/, edit' })).toBeVisible();
  await page.unroute('**/api/provider-nodes/*');

  // API Keys: endpoint card, generated key modal (shown once), restrict access picker modal, toggle, and delete.
  await page.goto('/dashboard/keys');
  await expect(page.getByRole('heading', { name: 'API Endpoint' })).toBeVisible();
  await expect(page.getByText('Require API key')).toBeVisible();

  await page.getByRole('button', { name: 'Create Key' }).first().click();
  await page.locator('#key-name').fill('UI Key');
  await page.getByRole('button', { name: 'Create', exact: true }).click();

  await expect(page.getByRole('heading', { name: 'API Key Created' })).toBeVisible();
  const clientSecret = await page.locator('#created-key-value').inputValue();
  expect(clientSecret).toMatch(/^sk-/);
  await page.getByRole('button', { name: 'Done' }).click();
  await expect(page.locator('body')).not.toContainText(clientSecret);

  const keyRow = page.locator('[data-key-row="UI Key"]');
  await expect(keyRow).toBeVisible();
  await expect(keyRow).toContainText('[REDACTED]');

  await keyRow.getByRole('switch', { name: 'Restrict access for UI Key' }).click();
  await expect(keyRow).toContainText('No combos or models allowed — this key can call nothing.');
  await keyRow.getByRole('button', { name: 'Add combo or model' }).click();
  await expect(page.getByRole('dialog', { name: 'Allowed for "UI Key"' })).toBeVisible();
  await page.locator('#key-custom-pattern').fill('openai/*');
  await page.getByRole('button', { name: 'Add pattern' }).click();
  await page.getByRole('button', { name: 'Close modal' }).click();
  await expect(keyRow).toContainText('openai/*');
  // New keys get the default request limits (120 req/min, 10 parallel).
  await expect(keyRow).toContainText('Speed: 120 req/min');
  await expect(keyRow).toContainText('Parallel: 10 max');

  // Limits modal: cancel discards draft, invalid/server failure retains draft, save preserves access & persists reload.
  await keyRow.getByRole('button', { name: 'Limits for UI Key' }).click();
  const limitsDialog = page.getByRole('dialog', { name: 'Limits for "UI Key"' });
  await expect(limitsDialog).toBeVisible();
  await limitsDialog.getByRole('checkbox', { name: 'No limit for Daily limit' }).uncheck();
  await limitsDialog.locator('#limit-input-dailyTokenLimit').fill('1500');
  await limitsDialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(limitsDialog).toHaveCount(0);

  await keyRow.getByRole('button', { name: 'Limits for UI Key' }).click();
  await expect(
    limitsDialog.getByRole('checkbox', { name: 'No limit for Daily limit' })
  ).toBeChecked();
  await limitsDialog.getByRole('checkbox', { name: 'No limit for Daily limit' }).uncheck();
  await limitsDialog.getByRole('button', { name: 'Save limits' }).click();
  await expect(limitsDialog.getByRole('alert')).toContainText('Daily limit');

  await limitsDialog.locator('#limit-input-dailyTokenLimit').fill('1500');
  await limitsDialog.getByRole('checkbox', { name: 'No limit for Requests per minute' }).uncheck();
  await limitsDialog.locator('#limit-input-rpmLimit').fill('12');

  let failOnce = true;
  await page.route('**/api/keys/*', async (route) => {
    if (failOnce && route.request().method() === 'PUT') {
      failOnce = false;
      await route.fulfill({
        status: 500,
        contentType: 'application/json',
        body: JSON.stringify({ error: 'simulated limits save failure' })
      });
      return;
    }
    await route.continue();
  });
  await limitsDialog.getByRole('button', { name: 'Save limits' }).click();
  await expect(limitsDialog.getByRole('alert')).toContainText('simulated limits save failure');
  await expect(limitsDialog.locator('#limit-input-dailyTokenLimit')).toHaveValue('1500');
  await expect(limitsDialog.locator('#limit-input-rpmLimit')).toHaveValue('12');

  await limitsDialog.getByRole('button', { name: 'Save limits' }).click();
  await expect(limitsDialog).toHaveCount(0);
  await expect(keyRow).toContainText('Daily: 0 / 1,500 tokens');
  await expect(keyRow).toContainText('Speed: 12 req/min');
  await expect(keyRow).not.toContainText('Monthly:');
  await expect(keyRow).toContainText('openai/*');

  await page.reload();
  const reloadedKeyRow = page.locator('[data-key-row="UI Key"]');
  await expect(reloadedKeyRow).toContainText('Daily: 0 / 1,500 tokens');
  await expect(reloadedKeyRow).toContainText('Speed: 12 req/min');
  await expect(reloadedKeyRow).not.toContainText('Monthly:');
  await expect(reloadedKeyRow).toContainText('openai/*');

  await reloadedKeyRow.getByRole('switch', { name: 'Disable UI Key' }).click();
  await expect(reloadedKeyRow).toContainText('Paused');
  await reloadedKeyRow.getByRole('switch', { name: 'Enable UI Key' }).click();
  await expect(reloadedKeyRow).not.toContainText('Paused');

  // Create and delete a temporary key to verify Delete flow cleanly.
  await page.getByRole('button', { name: 'Create Key' }).first().click();
  await page.locator('#key-name').fill('Temp Key');
  await page.getByRole('button', { name: 'Create', exact: true }).click();
  await page.getByRole('button', { name: 'Done' }).click();
  const tempKeyRow = page.locator('[data-key-row="Temp Key"]');
  await expect(tempKeyRow).toBeVisible();
  await tempKeyRow.getByRole('button', { name: 'Delete Temp Key' }).click();
  await expect(tempKeyRow).toHaveCount(0);

  // Combos & Model Alias: tabbed Combos + Model Alias modals, ModelPickerModal, reorder, and strategy switch.
  await page.goto('/dashboard/models');
  await expect(page.getByRole('heading', { name: 'Combos & Model Alias', level: 1 })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Combos & Model Alias' })).toBeVisible();
  await page.getByRole('tab', { name: /Model Alias/ }).click();
  await page.getByRole('button', { name: /Create Alias/ }).first().click();
  await page.locator('#alias-name').fill('fast');
  await page.locator('#alias-target').fill('openai/gpt-4o');
  await page.getByRole('dialog').getByRole('button', { name: 'Create Alias', exact: true }).click();
  const fastAliasRow = page.locator('[data-alias-row="fast"]');
  await expect(fastAliasRow).toBeVisible();
  await expect(fastAliasRow).toContainText('openai/gpt-4o');
  await page.getByRole('tab', { name: /Combos/ }).click();

  await page.getByRole('button', { name: 'Create Combo' }).first().click();
  await page.locator('#combo-name').fill('smart-ui');
  await page.getByRole('button', { name: 'Add Model' }).click();
  await expect(page.getByRole('dialog', { name: 'Add Model to Combo' })).toBeVisible();
  await page.locator('#key-custom-pattern').fill('openai/gpt-4o');
  await page.getByRole('button', { name: 'Add pattern' }).click();
  await page.locator('#key-custom-pattern').fill('claude/sonnet');
  await page.getByRole('button', { name: 'Add pattern' }).click();
  await page.getByRole('dialog', { name: 'Add Model to Combo' }).getByRole('button', { name: 'Close modal' }).click();

  await page.getByRole('button', { name: 'Move claude/sonnet up' }).click();
  await page.getByRole('button', { name: 'Create', exact: true }).click();
  const comboRow = page.locator('[data-combo-row="smart-ui"]');
  await expect(comboRow).toBeVisible();
  await expect(comboRow).toContainText('claude/sonnet');
  await comboRow.getByLabel('Strategy for smart-ui').selectOption('round-robin');
  await expect(comboRow.getByLabel('Strategy for smart-ui')).toHaveValue('round-robin');

  // Proxy Pools: SSRF block + redacted password.
  await page.goto('/dashboard/proxy-pools');
  await page.locator('#pool-id').fill('pool-bad');
  await page.locator('#pool-url').fill('http://127.0.0.1:8080');
  await page.getByRole('button', { name: 'Create Proxy Pool' }).click();
  await expect(page.getByRole('alert')).toContainText(/Request rejected \(400\)/i);

  const poolSecret = 'pool-e2e-secret';
  await page.locator('#pool-id').fill('pool-ui-1');
  await page.locator('#pool-url').fill('https://93.184.216.34:8443');
  await page.locator('#pool-password').fill(poolSecret);
  await page.getByRole('button', { name: 'Create Proxy Pool' }).click();
  await expect(page.getByRole('cell', { name: 'pool-ui-1', exact: true })).toBeVisible();
  await expect(page.getByText('password: [REDACTED]')).toBeVisible();
  await expect(page.locator('body')).not.toContainText(poolSecret);

  // Partial edit of existing proxy pool without re-entering password preserves redacted secret.
  await page.locator('tr', { hasText: 'pool-ui-1' }).getByRole('button', { name: 'Edit' }).click();
  await page.locator('#pool-status').fill('verified');
  await page.getByRole('button', { name: 'Save Proxy Pool' }).click();
  await expect(page.locator('tr', { hasText: 'pool-ui-1' })).toContainText('password: [REDACTED]');
  await expect(page.locator('body')).not.toContainText(poolSecret);

  // Row-level Test action on proxy pool invokes /api/proxy-pools/{id}/test and updates testStatus cleanly.
  await page.locator('tr', { hasText: 'pool-ui-1' }).getByRole('button', { name: 'Test' }).click();
  await expect(page.getByRole('status')).toContainText('Proxy pool "pool-ui-1" probe:', { timeout: 15_000 });
  await expect(page.locator('tr', { hasText: 'pool-ui-1' })).toContainText(/ok|unreachable|timeout|tls_failed/);

  // Usage page Overview + Details render cleanly (pricing UI removed per UX decision).
  await page.goto('/dashboard/usage');
  await expect(page.getByRole('heading', { name: 'Usage & Redacted Request Details', level: 1 })).toBeVisible();
  await expect(page.getByLabel('Live Provider Topology')).toBeVisible();
  await page.getByRole('tab', { name: 'Details' }).click();
  await expect(page.getByRole('heading', { name: 'Sanitized Request Details' })).toBeVisible();
  await expect(page.getByRole('heading', { name: /Model Pricing/ })).toHaveCount(0);

  await page.goto('/dashboard');
  await expect(page.getByRole('heading', { name: 'Core Overview' })).toBeVisible();

  // Settings & re-auth DB export (must reject wrong password, allow valid password, never expose plaintext secrets).
  await page.goto('/dashboard/settings');
  await expect(page.getByText('Dashboard login')).toBeVisible();
  await expect(page.locator('.settings-ctrl .rx-badge.ok')).toContainText('Required');
  await page.locator('#settings-fallback-strategy').selectOption('round-robin');
  await page.getByRole('button', { name: 'Save Settings' }).click();
  await expect(page.locator('.rx-success-toast[role="status"]')).toContainText('Saved server settings.');

  await page.getByRole('button', { name: 'Advanced JSON' }).click();
  await expect(page.locator('#settings-json')).toBeVisible();
  await page.getByRole('button', { name: 'Cancel' }).click();

  await page.locator('#settings-tab-security').click();
  await page.getByRole('button', { name: 'Download Backup' }).click();
  await page.locator('#reauth-password').fill('wrong-password');
  await page.locator('#backup-passphrase').fill('e2e backup passphrase');
  await page.locator('#backup-passphrase-confirm').fill('e2e backup passphrase');
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByRole('dialog').getByRole('alert')).toBeVisible();

  // A short passphrase is rejected before any request is sent.
  await page.locator('#reauth-password').fill(password);
  await page.locator('#backup-passphrase').fill('short');
  await page.locator('#backup-passphrase-confirm').fill('short');
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('at least 12 characters');

  // A mismatched passphrase confirmation is rejected before any request is sent.
  await page.locator('#reauth-password').fill(password);
  await page.locator('#backup-passphrase').fill('e2e backup passphrase');
  await page.locator('#backup-passphrase-confirm').fill('e2e backup passphrasE');
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('do not match');
  await expect(page.getByLabel('Export summary')).toHaveCount(0);

  await page.locator('#reauth-password').fill(password);
  await page.locator('#backup-passphrase').fill('e2e backup passphrase');
  await page.locator('#backup-passphrase-confirm').fill('e2e backup passphrase');
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByLabel('Export summary')).toContainText('1 API keys');
  await expect(page.getByLabel('Export summary')).toContainText('1 connections');
  await expect(page.getByLabel('Export summary')).toContainText('1 proxy pools');
  await page.getByRole('button', { name: 'View JSON' }).click();
  const exportedBundle = await page.locator('#db-export-json').inputValue();
  expect(exportedBundle).not.toContain(providerSecret);
  expect(exportedBundle).not.toContain(clientSecret);
  expect(exportedBundle).not.toContain(poolSecret);
  expect(exportedBundle).toContain('routrix-encrypted-export-v2');

  // A failed re-export clears any previous export summary and Save File actions.
  await page.locator('#reauth-password').fill(password);
  await page.locator('#backup-passphrase').fill('e2e backup passphrase');
  await page.locator('#backup-passphrase-confirm').fill('mismatch-passphrase');
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('do not match');
  await expect(page.getByLabel('Export summary')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Save File' })).toHaveCount(0);

  // Re-exporting and clicking Save File downloads the JSON, closes the dialog, and resets state.
  await page.locator('#reauth-password').fill(password);
  await page.locator('#backup-passphrase').fill('e2e backup passphrase');
  await page.locator('#backup-passphrase-confirm').fill('e2e backup passphrase');
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByLabel('Export summary')).toBeVisible();
  const [backupDownload] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('button', { name: 'Save File' }).click()
  ]);
  expect(backupDownload.suggestedFilename()).toBe('routrix-database-export.json');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('.rx-success-toast[role="status"]')).toHaveCount(0);
  await expect(page.locator('.rx-banner[role="alert"]')).toHaveCount(0);

  // Reopening Download Backup starts clean with no leftover summary, buttons, or inputs.
  await page.getByRole('button', { name: 'Download Backup' }).click();
  const reopenedBackupDialog = page.getByRole('dialog', { name: 'Download Backup' });
  await expect(reopenedBackupDialog).toBeVisible();
  await expect(reopenedBackupDialog.getByLabel('Export summary')).toHaveCount(0);
  await expect(reopenedBackupDialog.getByRole('button', { name: 'View JSON' })).toHaveCount(0);
  await expect(reopenedBackupDialog.getByRole('button', { name: 'Save File' })).toHaveCount(0);
  await expect(reopenedBackupDialog.getByRole('alert')).toHaveCount(0);
  await expect(reopenedBackupDialog.getByRole('status')).toHaveCount(0);
  await expect(page.locator('#reauth-password')).toHaveValue('');
  await expect(page.locator('#backup-passphrase')).toHaveValue('');
  await expect(page.locator('#backup-passphrase-confirm')).toHaveValue('');
  await page.getByRole('button', { name: 'Close', exact: true }).click();

  // Interactive /dashboard/playground renders inside DashboardShell sidebar, supports searchable API key & Model selects without preset creation, collapsible system prompt, and key-scoped errors.
  await page.goto('/dashboard/playground');
  await expect(page.getByRole('navigation', { name: 'Dashboard navigation' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Playground' })).toBeVisible();
  await page.locator('#chat-api-key').click();
  await expect(page.locator('#chat-api-key-listbox')).toContainText('UI Key');
  await page.locator('#chat-api-key-search').fill('UI Key');
  await page.locator('#chat-api-key-listbox').getByRole('option', { name: /UI Key/ }).click();

  await page.locator('#chat-model-input').click();
  await expect(page.locator('#chat-model-input-listbox')).toContainText('fast -> openai/gpt-4o');
  await page.locator('#chat-model-input-search').fill('nonexistent-preset-xyz');
  await expect(page.locator('#chat-model-input-listbox')).toContainText('No matching models, combos, or aliases.');
  await expect(page.locator('#chat-model-input-listbox')).not.toContainText('Use custom');
  await page.locator('#chat-model-input-search').fill('smart-ui');
  await page.locator('#chat-model-input-listbox').getByRole('option', { name: /smart-ui/ }).click();

  await expect(page.getByRole('button', { name: 'Usage off' })).toBeDisabled();
  await expect(page.getByRole('link', { name: 'Turn on in Usage' })).toHaveAttribute('href', '/dashboard/usage');
  await expect(page.locator('#chat-stream')).toBeChecked();
  await expect(page.locator('#chat-system')).toHaveCount(0);
  await page.getByRole('button', { name: 'System prompt' }).click();
  await expect(page.locator('#chat-system')).toBeVisible();
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Select a target model/combo/alias and enter a prompt message.');

  await page.locator('#chat-prompt').fill('Hello Routrix');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Gateway error (403):');
  void allowPlaygroundNotFound;

  // Legacy 9router db.json import via /dashboard/settings strips password, seals secrets, and persists providers/combos/aliases.
  await page.goto('/dashboard/settings?tab=security');
  const nineRouterSecret = 'weize-e2e-plaintext-secret';
  const nineRouterKey = 'sk-e2e-9router-legacy-key';
  const nineRouterBundle = JSON.stringify({
    settings: {
      password: '$2b$10$legacybcryptplaceholder',
      fallbackStrategy: 'round-robin'
    },
    providerConnections: [
      {
        id: 'conn-9router-weize',
        provider: 'openai-compatible-chat-5963',
        authType: 'apikey',
        name: 'premkey',
        priority: 1,
        isActive: true,
        apiKey: nineRouterSecret,
        providerSpecificData: {
          prefix: 'weize',
          baseUrl: 'https://weizerouter.web.id/v1',
          connectionProxyEnabled: false,
          connectionProxyUrl: ''
        }
      }
    ],
    providerNodes: [
      {
        id: 'openai-compatible-chat-5963',
        type: 'openai-compatible',
        name: 'Weize Router',
        prefix: 'weize',
        baseUrl: 'https://weizerouter.web.id/v1'
      }
    ],
    proxyPools: [],
    apiKeys: [
      {
        id: 'key-9router-1',
        key: nineRouterKey,
        name: 'MacHost',
        isActive: true,
        access: { restricted: true, allow: ['Fast'] }
      }
    ],
    combos: [
      {
        id: 'combo-fast',
        name: 'Fast',
        kind: null,
        models: ['weize/wz/deepseek-v4.1-flash']
      }
    ],
    modelAliases: { quick: 'Fast' },
    customModels: [{ id: 'wz/deepseek-v4.1-flash', name: 'wz/deepseek-v4.1-flash' }],
    pricing: {}
  });
  await page.getByRole('button', { name: 'Import Backup' }).click();
  await page.locator('#db-import-json').fill(nineRouterBundle);
  await expect(page.getByLabel('Import candidate summary')).toContainText('Legacy 9router db.json');
  await expect(page.getByLabel('Import candidate summary')).toContainText('1 connections');
  await page.locator('#reauth-password').fill(password);
  await page.getByRole('button', { name: 'Import Database Atomically' }).click();
  await expect(page.locator('.rx-success-toast[role="status"]')).toContainText('Imported encrypted database snapshot atomically.');

  await page.goto('/dashboard/providers');
  const importedNodeCard = page.locator('[data-provider-card="openai-compatible-chat-5963"]');
  await expect(importedNodeCard).toBeVisible();
  await importedNodeCard.click();
  const importedConnRow = page.locator('[data-connection-id="conn-9router-weize"]');
  await expect(importedConnRow).toBeVisible();
  await expect(importedConnRow).not.toContainText('apiKey');
  await expect(page.locator('body')).not.toContainText(nineRouterSecret);

  await page.goto('/dashboard/models');
  await expect(page.locator('[data-combo-row="Fast"]')).toBeVisible();
  await page.getByRole('tab', { name: /Model Alias/ }).click();
  await expect(page.locator('[data-alias-row="quick"]')).toContainText('Fast');

  // Mobile shell (375x812): shows compact top bar and page content first, with accessible slide-over drawer.
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto('/dashboard/settings?tab=security');
  const mobileBar = page.locator('.rx-mobile-bar');
  const settingsHeading = page.getByRole('heading', { name: 'Settings & Backup', level: 1 });
  const menuButton = page.getByRole('button', { name: 'Navigation menu' });
  const nav = page.getByRole('navigation', { name: 'Dashboard navigation' });

  await expect(mobileBar).toBeVisible();
  await expect(settingsHeading).toBeVisible();
  await expect(menuButton).toBeVisible();
  await expect(menuButton).toHaveAttribute('aria-expanded', 'false');
  await expect(nav).toBeHidden();
  // The closed drawer only turns inert once the shell has hydrated and
  // detected the mobile viewport; clicking the menu before that is lost.
  await expect(page.locator('#rx-dashboard-sidebar')).toHaveAttribute('inert', '');

  const mobileLayout = await page.evaluate(() => ({
    viewport: document.documentElement.clientWidth,
    scrollWidth: document.documentElement.scrollWidth,
    headingTop: document.querySelector('.rx-header h1')!.getBoundingClientRect().top,
    menuBtn: document.querySelector('.rx-mobile-menu-btn')!.getBoundingClientRect()
  }));
  expect(mobileLayout.scrollWidth).toBeLessThanOrEqual(mobileLayout.viewport);
  expect(mobileLayout.headingTop).toBeLessThan(220);
  expect(mobileLayout.menuBtn.width).toBeGreaterThanOrEqual(44);
  expect(mobileLayout.menuBtn.height).toBeGreaterThanOrEqual(44);

  await menuButton.click();
  await expect(menuButton).toHaveAttribute('aria-expanded', 'true');
  await expect(nav).toBeVisible();
  await expect(page.getByRole('button', { name: 'Close menu' })).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(menuButton).toHaveAttribute('aria-expanded', 'false');
  await expect(nav).toBeHidden();
  await expect(menuButton).toBeFocused();

  await menuButton.click();
  await nav.getByRole('link', { name: 'Usage' }).click();
  await expect(page).toHaveURL(/\/dashboard\/usage$/);
  await expect(menuButton).toHaveAttribute('aria-expanded', 'false');
  await expect(nav).toBeHidden();

  // Desktop viewport (1440x900) keeps fixed sidebar and hides mobile bar.
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(mobileBar).toBeHidden();
  await expect(nav).toBeVisible();

  // Sign out cleanly returns to login.
  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page).toHaveURL(/\/dashboard\/login$/);

  expect(unexpectedResponses).toEqual([]);
  expect(runtimeConsoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('playground keeps partial text, toggles reasoning by keyboard, and reports an interrupted stream', async ({ page }) => {
  const sse = (data: unknown) => `data: ${typeof data === 'string' ? data : JSON.stringify(data)}\n\n`;
  const delta = (value: Record<string, unknown>) => sse({ choices: [{ delta: value }] });
  const replies = [
    delta({ reasoning_content: 'Weighing the options.' }) +
      delta({ content: 'Partial answer' }) +
      sse({ error: { message: 'Upstream stalled.', type: 'api_error', code: 'idle_timeout' } }) +
      sse('[DONE]'),
    delta({ content: 'Cut off here' })
  ];
  const requests: string[] = [];
  await page.route('**/api/combos', (route) =>
    route.fulfill({ json: { combos: [{ id: 'combo-stream', name: 'stream-test', kind: 'fallback', models: [] }] } })
  );
  await page.route('**/api/dashboard/chat/completions', (route) => {
    requests.push(route.request().postData() ?? '');
    // The third request never gets an answer, so the test can stop it.
    if (requests.length === 3) return;
    return route.fulfill({ contentType: 'text/event-stream', body: replies[requests.length - 1] });
  });

  await page.goto('/dashboard/playground');
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard$/);
  await page.goto('/dashboard/playground');
  await expect(page.locator('#chat-model-input')).toContainText('stream-test');

  await page.locator('#chat-prompt').fill('First');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Gateway error (504): Upstream stalled.');
  await expect(page.locator('.reply-body', { hasText: 'Partial answer' })).toBeVisible();

  const toggle = page.getByRole('button', { name: 'Reasoning' });
  const panel = page.locator('.reply-reasoning-body');
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(panel).toBeHidden();
  await toggle.focus();
  await page.keyboard.press('Enter');
  await expect(toggle).toHaveAttribute('aria-expanded', 'true');
  await expect(panel).toBeVisible();
  await expect(panel).toHaveText('Weighing the options.');

  await page.setViewportSize({ width: 375, height: 812 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
  await page.keyboard.press('Space');
  await expect(panel).toBeHidden();

  await page.locator('#chat-prompt').fill('Second');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('The response stream was interrupted before it finished.');
  await expect(page.locator('.reply-body', { hasText: 'Cut off here' })).toBeVisible();
  // The failed turn is not part of the history of the next request.
  expect(JSON.parse(requests[1]).messages).toEqual([{ role: 'user', content: 'Second' }]);

  await page.locator('#chat-prompt').fill('Third');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect.poll(() => requests.length).toBe(3);
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(page.getByRole('button', { name: 'Send', exact: true })).toBeEnabled();
  await expect(page.locator('#chat-prompt')).toHaveValue('Third');
  await expect(page.getByRole('alert')).toHaveCount(0);
});

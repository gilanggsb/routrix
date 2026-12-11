import { test as base, chromium, expect, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { safePasswordSubmit } from './auth-test-helpers';
// @ts-ignore Node APIs are used only to read a private owned runtime value.
import { readFile, realpath } from 'node:fs/promises';
// @ts-ignore Node APIs are used only for bounded loopback/control transports.
import { createConnection, type Socket } from 'node:net';
// @ts-ignore Node globals are supplied by the Playwright runner.
declare const process: { env: Record<string, string | undefined> };

const origin = 'http://127.0.0.1:20127';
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
  await expect(page).toHaveURL(/\/dashboard\/chat$/);
  await expect(page.getByRole('link', { name: 'Providers' })).toBeVisible();

  // Providers & Nodes: SSRF validation error + redacted credentials.
  await page.goto('/dashboard/providers');
  await expect(page.getByRole('heading', { name: /Providers/ })).toBeVisible();
  await page.locator('#validate-url').fill('http://169.254.169.254/latest/meta-data');
  await page.getByRole('button', { name: 'Validate Target' }).click();
  await expect(page.getByRole('alert')).toContainText(/Request rejected \(400\)/i);

  const providerSecret = 'sk-e2e-upstream-provider-secret';
  await page.locator('#conn-id').fill('conn-ui-1');
  await page.locator('#conn-name').fill('UI OpenAI');
  await page.locator('#conn-base-url').fill('https://93.184.216.34/v1');
  await page.locator('#conn-api-key').fill(providerSecret);
  await page.getByRole('button', { name: 'Create Connection' }).click();
  await expect(page.getByRole('cell', { name: 'conn-ui-1', exact: true })).toBeVisible();
  await expect(page.getByText('apiKey: [REDACTED]')).toBeVisible();
  await expect(page.locator('body')).not.toContainText(providerSecret);

  // Partial edit of existing connection without re-entering apiKey preserves redacted secret.
  await page.locator('tr', { hasText: 'conn-ui-1' }).getByRole('button', { name: 'Edit' }).click();
  await page.locator('#conn-name').fill('UI OpenAI Updated');
  await page.getByRole('button', { name: 'Save Connection' }).click();
  await expect(page.locator('tr', { hasText: 'conn-ui-1' })).toContainText('UI OpenAI Updated');
  await expect(page.locator('tr', { hasText: 'conn-ui-1' })).toContainText('apiKey: [REDACTED]');
  await expect(page.locator('body')).not.toContainText(providerSecret);

  await page.locator('#node-id').fill('node-ui-1');
  await page.locator('#node-name').fill('UI Node');
  await page.locator('#node-base-url').fill('https://93.184.216.34/v1');
  await page.getByRole('button', { name: 'Create Node' }).click();
  await expect(page.getByRole('cell', { name: 'node-ui-1', exact: true })).toBeVisible();
  await expect(page.locator('tr', { hasText: 'conn-ui-1' }).getByRole('button', { name: 'Test' })).toBeVisible();
  await expect(page.locator('tr', { hasText: 'node-ui-1' }).getByRole('button', { name: 'Test' })).toBeVisible();

  // API Keys: metadata-only projection without raw key leakage.
  await page.goto('/dashboard/keys');
  const clientSecret = 'sk-e2e-client-key-secret';
  await page.locator('#key-id').fill('key-ui-1');
  await page.locator('#key-name').fill('UI Key');
  await page.locator('#key-secret').fill(clientSecret);
  await page.locator('#key-allow').fill('openai/*,fast');
  await page.getByRole('button', { name: 'Create Key' }).click();
  await expect(page.getByRole('cell', { name: 'key-ui-1', exact: true })).toBeVisible();
  await expect(page.locator('body')).not.toContainText(clientSecret);

  // Models & Combos: T0.10 alias ordering + combo creation.
  await page.goto('/dashboard/models');
  await page.locator('#alias-name').fill('fast');
  await page.locator('#alias-target').fill('openai/gpt-4o');
  await page.getByRole('button', { name: 'Save Alias' }).click();
  await expect(page.getByText('Mapped alias "fast" -> "openai/gpt-4o".')).toBeVisible();

  await page.locator('#combo-id').fill('combo-ui-1');
  await page.locator('#combo-name').fill('smart-ui');
  await page.getByRole('button', { name: 'Create Combo' }).click();
  await expect(page.getByRole('cell', { name: 'combo-ui-1', exact: true })).toBeVisible();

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

  // Usage page pricing editor + Overview render cleanly.
  await page.goto('/dashboard/usage');
  await expect(page.getByRole('heading', { name: 'Usage & Redacted Request Details', level: 1 })).toBeVisible();
  await expect(page.getByRole('heading', { name: /Model Pricing/ })).toBeVisible();
  await page.locator('#pricing-model').fill('openai/gpt-4o-mini');
  await page.locator('#pricing-input').fill('1.25');
  await page.locator('#pricing-output').fill('3.5');
  await page.getByRole('button', { name: 'Save Rate' }).click();
  await expect(page.locator('tr', { hasText: 'openai/gpt-4o-mini' })).toContainText('override');
  await page.locator('tr', { hasText: 'openai/gpt-4o-mini' }).getByRole('button', { name: 'Reset' }).click();
  await expect(page.locator('tr', { hasText: 'openai/gpt-4o-mini' })).toContainText('default');

  await page.goto('/dashboard');
  await expect(page.getByRole('heading', { name: 'Core Overview' })).toBeVisible();

  // Settings & re-auth DB export (must reject wrong password, allow valid password, never expose plaintext secrets).
  await page.goto('/dashboard/settings');
  await expect(page.getByText('requireLogin: true')).toBeVisible();
  await page.locator('#reauth-password').fill('wrong-password');
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByRole('alert')).toBeVisible();

  await page.locator('#reauth-password').fill(password);
  await page.getByRole('button', { name: 'Export Database' }).click();
  await expect(page.getByLabel('Export summary')).toContainText('"apiKeys": 1');
  await expect(page.getByLabel('Export summary')).toContainText('"providerConnections": 1');
  await expect(page.getByLabel('Export summary')).toContainText('"proxyPools": 1');
  const exportedBundle = await page.locator('#db-import-json').inputValue();
  expect(exportedBundle).not.toContain(providerSecret);
  expect(exportedBundle).not.toContain(clientSecret);
  expect(exportedBundle).not.toContain(poolSecret);

  // Interactive /dashboard/chat playground validates empty input, supports stream toggle, handles gateway errors cleanly, and keeps Try local chat intact.
  await page.goto('/dashboard/chat');
  await expect(page.getByRole('heading', { name: 'Gateway Chat Playground' })).toBeVisible();
  await expect(page.locator('#chat-model-select')).toContainText('fast -> openai/gpt-4o');
  await expect(page.locator('#chat-stream')).toBeChecked();
  await page.getByRole('button', { name: 'Send Chat' }).click();
  await expect(page.getByRole('alert')).toContainText('Enter both a target model/alias/combo and a prompt message.');

  allowPlaygroundNotFound = true;
  await page.locator('#chat-model-input').fill('claude/unconfigured-model');
  await page.locator('#chat-prompt').fill('Hello Routrix');
  await page.getByRole('button', { name: 'Send Chat' }).click();
  await expect(page.getByRole('alert')).toContainText('Gateway error (404): no active provider credentials');
  allowPlaygroundNotFound = false;

  await page.getByRole('button', { name: 'Try local chat' }).click();
  await expect(page.getByRole('status')).toContainText('Chat unavailable');

  // Legacy 9router db.json import via /dashboard/settings strips password, seals secrets, and persists providers/combos/aliases.
  await page.goto('/dashboard/settings');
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
  await page.locator('#db-import-json').fill(nineRouterBundle);
  await expect(page.getByLabel('Import candidate summary')).toContainText('Legacy 9router db.json');
  await expect(page.getByLabel('Import candidate summary')).toContainText('1 connections');
  await page.locator('#reauth-password').fill(password);
  await page.getByRole('button', { name: 'Import Database Atomically' }).click();
  await expect(page.getByRole('status')).toContainText('Imported encrypted database snapshot atomically.');

  await page.goto('/dashboard/providers');
  await expect(page.getByRole('cell', { name: 'conn-9router-weize', exact: true })).toBeVisible();
  await expect(page.locator('tr', { hasText: 'conn-9router-weize' })).toContainText('[REDACTED]');
  await expect(page.locator('body')).not.toContainText(nineRouterSecret);

  await page.goto('/dashboard/models');
  await expect(page.locator('tr', { hasText: 'quick' })).toContainText('Fast');
  await expect(page.getByRole('cell', { name: 'Fast', exact: true }).first()).toBeVisible();

  // Sign out cleanly returns to login.
  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page).toHaveURL(/\/dashboard\/login$/);

  expect(unexpectedResponses).toEqual([]);
  expect(runtimeConsoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

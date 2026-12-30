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
const port = Number(process.env.ROUTRIX_E2E_PORT ?? 20127);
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
let wrongPassword = '';
test.beforeAll(async () => {
  const path = process.env.ROUTRIX_TEST_CREDENTIAL_PATH;
  if (path === undefined) throw new Error('runtime value unavailable');
  try { password = await readFile(path, 'utf8'); } catch { throw new Error('runtime value unavailable'); }
  if (password.length === 0 || password.length > 4096) throw new Error('runtime value unavailable');
  wrongPassword = `${password.slice(0, Math.max(1, password.length - 1))}x`;
});
test.describe.configure({ mode: 'serial' });
test.setTimeout(90_000);

function requireStatus(actual: number, expected: number, diagnostic: string) {
  if (actual !== expected) throw new Error(diagnostic);
}

async function login(page: Page) {
  await page.goto('/dashboard/login').catch(() => { throw new Error('safe login navigation failed'); });
  await page.getByRole('button', { name: 'Sign in' }).waitFor({ state: 'visible' }).catch(() => { throw new Error('safe login form unavailable'); });
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeEnabled().catch(() => { throw new Error('safe login form unavailable'); });
  await safePasswordSubmit(page, password);
  await expect(page).toHaveURL(/\/dashboard$/).catch(async () => {
    const status = await page.getByRole('status').innerText().catch(() => 'missing');
    throw new Error(status.includes('denied') ? 'safe login denied' : status.includes('unavailable') ? 'safe login unavailable' : 'safe login result failed');
  });
}

type RawHeader = readonly [string, string];
type RawResponse = { status: number; setCookie?: string; body: string };

async function rawLoopbackResponse(path: string, method: string, headers: RawHeader[], body = ''): Promise<RawResponse> {
  return new Promise((resolvePromise, reject) => {
    const socket = createConnection({ host, port });
    let response = '';
    let settled = false;
    const fail = () => {
      if (settled) return;
      settled = true;
      socket.destroy();
      reject(new Error('loopback request failed'));
    };
    socket.setEncoding('ascii');
    socket.setTimeout(transportTimeoutMs);
    socket.once('connect', () => {
      const lines = [`${method} ${path} HTTP/1.1`, `Host: ${host}:${port}`, 'Connection: close'];
      for (const [name, value] of headers) lines.push(`${name}: ${value}`);
      if (body !== '') lines.push(`Content-Length: ${new TextEncoder().encode(body).length}`);
      socket.write(`${lines.join('\r\n')}\r\n\r\n${body}`);
    });
    socket.on('data', (chunk: string) => {
      if (response.length < 131072) response += chunk.slice(0, 131072 - response.length);
    });
    socket.once('timeout', fail);
    socket.once('error', fail);
    socket.once('end', () => {
      if (settled) return;
      settled = true;
      const match = /^HTTP\/1\.1 (\d{3}) /.exec(response);
      const boundary = response.indexOf('\r\n\r\n');
      if (match === null || boundary === -1) return reject(new Error('loopback response invalid'));
      const headerLines = response.slice(0, boundary).split('\r\n');
      const setCookieLine = headerLines.find((line) => line.toLowerCase().startsWith('set-cookie:'));
      resolvePromise({
        status: Number(match[1]),
        setCookie: setCookieLine?.slice(setCookieLine.indexOf(':') + 1).trim(),
        body: response.slice(boundary + 4)
      });
    });
  });
}

async function rawLoopbackRequest(path: string, method: string, headers: RawHeader[], body = ''): Promise<number> {
  return (await rawLoopbackResponse(path, method, headers, body)).status;
}

async function apiLogin() {
  const response = await rawLoopbackResponse('/api/auth/login', 'POST', [
    ['content-type', 'application/json'],
    ['origin', origin],
    ['sec-fetch-site', 'same-origin']
  ], JSON.stringify({ password }));
  requireStatus(response.status, 200, 'owned login setup failed');
  const setCookie = response.setCookie;
  if (setCookie === undefined) throw new Error('owned login cookie missing');
  const separator = setCookie.indexOf(';');
  if (separator <= 0) throw new Error('owned login cookie invalid');
  return { cookie: setCookie.slice(0, separator), setCookie };
}

async function apiCsrf(cookie: string) {
  const response = await rawLoopbackResponse('/api/auth/csrf', 'GET', [['cookie', cookie]]);
  requireStatus(response.status, 200, 'owned CSRF setup failed');
  let body: unknown;
  try { body = JSON.parse(response.body); } catch { throw new Error('owned CSRF shape invalid'); }
  if (typeof body !== 'object' || body === null || !('csrfToken' in body) || typeof body.csrfToken !== 'string') {
    throw new Error('owned CSRF shape invalid');
  }
  return body.csrfToken;
}

async function control(command: 'restart' | 'rotate') {
  const validated = await validatedControlDirectory();
  await new Promise<void>((resolvePromise, reject) => {
    const socket = createConnection(`${validated}/control.sock`);
    let output = '';
    socket.setEncoding('utf8');
    socket.setTimeout(transportTimeoutMs);
    socket.once('connect', () => socket.write(`${command}\n`));
    socket.on('data', (chunk: string) => {
      output += chunk;
      if (output.length > 16) socket.destroy(new Error('owned control response invalid'));
    });
    socket.once('timeout', () => socket.destroy(new Error('owned control timed out')));
    socket.once('error', () => reject(new Error('owned control failed')));
    socket.once('end', () => {
      if (output === 'ok\n') resolvePromise();
      else reject(new Error('owned control failed'));
    });
  });
}

async function expectSessionDenied(cookie: string, diagnostic: string) {
  requireStatus(await rawLoopbackRequest('/api/auth/session', 'GET', [['cookie', cookie]]), 401, diagnostic);
}

function safeCookieFlags(setCookie: string) {
  const parts = setCookie.split(';').map((part) => part.trim());
  return {
    hasDomain: parts.some((part) => part.toLowerCase().startsWith('domain=')),
    httpOnly: parts.some((part) => part.toLowerCase() === 'httponly'),
    sameSiteLax: parts.some((part) => part.toLowerCase() === 'samesite=lax'),
    pathRoot: parts.some((part) => part.toLowerCase() === 'path=/'),
    secure: parts.some((part) => part.toLowerCase() === 'secure')
  };
}

test('production same-origin session flow stays cookie-backed and redacts auth material', async ({ page }) => {
  const sensitiveConsoleEntry: boolean[] = [];
  let thirdPartyRequestSeen = false;
  page.on('console', (message) => sensitiveConsoleEntry.push(message.text().includes(password) || message.text().includes(wrongPassword)));
  page.on('request', (browserRequest) => {
    if (new URL(browserRequest.url()).hostname !== host) thirdPartyRequestSeen = true;
  });

  requireStatus(await rawLoopbackRequest('/api/auth/session', 'GET', []), 401, 'anonymous session was not denied');
  await page.goto('/dashboard/playground');
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  if ((await page.locator('body').innerText()).includes(password)) throw new Error('password appeared in UI');

  await safePasswordSubmit(page, wrongPassword);
  await expect(page.getByRole('status')).toContainText('Sign-in denied');
  if ((await page.locator('body').innerText()).includes(wrongPassword)) throw new Error('invalid password appeared in UI');

  await login(page);
  await page.goto('/dashboard/playground');
  await expect(page.getByRole('status')).toContainText('Authenticated');
  const session = (await page.context().cookies()).find((cookie) => cookie.name === 'routrix_session');
  if (session === undefined) throw new Error('owned browser session setup failed');
  expect({
    httpOnly: session.httpOnly,
    sameSite: session.sameSite,
    path: session.path,
    secure: session.secure,
    domain: session.domain
  }).toEqual({ httpOnly: true, sameSite: 'Lax', path: '/', secure: false, domain: host });
  const apiSession = await apiLogin();
  expect(safeCookieFlags(apiSession.setCookie)).toEqual({
    hasDomain: false,
    httpOnly: true,
    sameSiteLax: true,
    pathRoot: true,
    secure: false
  });

  await page.reload();
  await expect(page.getByRole('status')).toContainText('Authenticated');
  await expect(page.getByRole('heading', { name: 'Playground' })).toBeVisible();
  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  expect((await page.context().cookies()).some((cookie) => cookie.name === 'routrix_session')).toBe(false);
  expect(sensitiveConsoleEntry.some(Boolean)).toBe(false);
  expect(thirdPartyRequestSeen).toBe(false);
});

test('a default password or gate response shows only the change form', async ({ page }) => {
  const posts: string[] = [];
  const dataRequests: string[] = [];
  let refreshRequests = 0;
  page.on('request', (browserRequest) => {
    const path = new URL(browserRequest.url()).pathname;
    if (path === '/api/auth/password') posts.push(path);
    if (path === '/api/auth/refresh') refreshRequests += 1;
    if (path === '/api/providers' || path.startsWith('/api/usage')) dataRequests.push(path);
  });
  const hint = page.getByText('default: routrix-password');
  const form = page.getByRole('heading', { name: 'Change password' });
  const nav = page.getByRole('navigation', { name: 'Dashboard navigation' });

  await page.route('**/api/settings/require-login', (route) =>
    route.fulfill({ json: { requireLogin: true, defaultPassword: true } })
  );
  await page.goto('/dashboard/login');
  await expect(hint).toBeVisible();
  await safePasswordSubmit(page, password);
  await expect(form).toBeVisible();
  await expect(nav).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Sign out' })).toBeEnabled();

  await page.setViewportSize({ width: 375, height: 812 });
  await expect(page.getByRole('button', { name: 'Navigation menu' })).toHaveCount(0);
  const mobileSignOut = page.locator('.rx-mobile-signout');
  await expect(mobileSignOut).toBeVisible();
  await expect(mobileSignOut).toBeEnabled();
  const signOutBox = await mobileSignOut.boundingBox();
  expect(signOutBox?.height ?? 0).toBeGreaterThanOrEqual(44);
  await page.setViewportSize({ width: 1280, height: 720 });

  await page.goto('/dashboard/usage');
  await expect(form).toBeVisible();
  expect(dataRequests).toEqual([]);
  await page.getByLabel('Current password').fill('placeholder-current');
  await page.getByLabel('New Password', { exact: true }).fill('placeholder-next');
  await page.getByLabel('Confirm new password').fill('placeholder-other');
  await page.getByRole('button', { name: 'Update Password' }).click();
  await expect(page.getByRole('alert')).toContainText('do not match');
  expect(posts).toEqual([]);

  await page.unroute('**/api/settings/require-login');
  await page.route('**/api/providers', (route) =>
    route.fulfill({ status: 403, json: { error: 'password_change_required' } })
  );
  refreshRequests = 0;
  await page.goto('/dashboard/providers');
  await expect(form).toBeVisible();
  await expect(page).toHaveURL(/\/dashboard\/providers$/);
  expect(refreshRequests).toBe(0);

  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page).toHaveURL(/\/dashboard\/login$/);
  await expect(hint).toHaveCount(0);
});

test('login metadata, malformed bodies, and forwarding spoofing fail closed without changing policy', async () => {
  const loginBody = JSON.stringify({ password });
  const cases: RawHeader[][] = [
    [['content-type', 'application/json']],
    [['content-type', 'application/json'], ['origin', origin], ['sec-fetch-site', 'invalid']],
    [['content-type', 'application/json'], ['origin', 'https://evil.invalid'], ['sec-fetch-site', 'cross-site']],
    [['content-type', 'application/json'], ['origin', origin], ['sec-fetch-site', 'cross-site']]
  ];
  for (const headers of cases) requireStatus(await rawLoopbackRequest('/api/auth/login', 'POST', headers, loginBody), 401, 'login metadata denial failed');
  requireStatus(await rawLoopbackRequest('/api/auth/login', 'POST', [['content-type', 'application/json'], ['origin', origin], ['sec-fetch-site', 'same-origin']], '{'), 400, 'malformed unauthenticated body was not rejected');
  requireStatus(await rawLoopbackRequest('/api/auth/login', 'POST', [['content-type', 'application/json'], ['origin', origin], ['sec-fetch-site', 'same-origin']], JSON.stringify({ password: 'x'.repeat(9000) })), 413, 'oversized unauthenticated body was not rejected');
  const spoofed = await rawLoopbackResponse('/api/auth/login', 'POST', [
    ['content-type', 'application/json'], ['origin', origin], ['sec-fetch-site', 'same-origin'],
    ['host', 'evil.invalid'], ['forwarded', 'for=203.0.113.1;proto=https'],
    ['x-forwarded-host', 'evil.invalid'], ['x-forwarded-proto', 'https'],
    ['x-forwarded-for', '203.0.113.2'], ['x-real-ip', '203.0.113.3']
  ], loginBody);
  requireStatus(spoofed.status, 200, 'forwarding headers changed login policy');
  if (spoofed.setCookie === undefined) throw new Error('spoofed login cookie missing');
  if (safeCookieFlags(spoofed.setCookie).secure) throw new Error('forwarding headers changed cookie policy');
});

test('CSRF missing, wrong, duplicate, and valid authenticated mutation controls are enforced', async () => {
  const { cookie } = await apiLogin();
  const csrf = await apiCsrf(cookie);
  const body = JSON.stringify({ alias: 'owned', model: 'synthetic' });
  const common: RawHeader[] = [
    ['content-type', 'application/json'],
    ['origin', origin],
    ['sec-fetch-site', 'same-origin'],
    ['cookie', cookie]
  ];
  requireStatus(await rawLoopbackRequest('/api/models/alias', 'PUT', common, body), 401, 'missing CSRF was accepted');
  requireStatus(await rawLoopbackRequest('/api/models/alias', 'PUT', [...common, ['x-csrf-token', 'wrong']], body), 401, 'wrong CSRF was accepted');
  requireStatus(
    await rawLoopbackRequest('/api/models/alias', 'PUT', [...common, ['x-csrf-token', csrf], ['x-csrf-token', csrf]], body),
    401,
    'duplicate CSRF was accepted'
  );
  requireStatus(await rawLoopbackRequest('/api/models/alias', 'PUT', [...common, ['x-csrf-token', csrf]], body), 200, 'valid CSRF was denied');
});

test('authenticated origin and Fetch Metadata are exact and logout revokes replay', async () => {
  const { cookie } = await apiLogin();
  const csrf = await apiCsrf(cookie);
  const base: RawHeader[] = [['content-type', 'application/json'], ['cookie', cookie], ['x-csrf-token', csrf]];
  const denied: RawHeader[][] = [
    [...base, ['sec-fetch-site', 'same-origin']],
    [...base, ['origin', 'https://evil.invalid'], ['sec-fetch-site', 'same-origin']],
    [...base, ['origin', origin], ['origin', origin], ['sec-fetch-site', 'same-origin']],
    [...base, ['origin', origin]],
    [...base, ['origin', origin], ['sec-fetch-site', 'cross-site']],
    [...base, ['origin', origin], ['sec-fetch-site', 'same-origin'], ['sec-fetch-site', 'same-origin']]
  ];
  for (const headers of denied) requireStatus(await rawLoopbackRequest('/api/auth/logout', 'POST', headers), 401, 'authenticated metadata denial failed');
  requireStatus(await rawLoopbackRequest('/api/auth/logout', 'POST', [...base, ['origin', origin], ['sec-fetch-site', 'same-origin']]), 200, 'valid authenticated metadata was denied');
  await expectSessionDenied(cookie, 'revoked session replay was accepted');
});

test('tampering, owned restart, and owned key rotation deny existing sessions', async ({ page }) => {
  const { cookie: tamperCookie } = await apiLogin();
  const separator = tamperCookie.lastIndexOf('=');
  if (separator < 0 || separator === tamperCookie.length - 1) throw new Error('owned session cookie invalid');
  const final = tamperCookie.endsWith('a') ? 'b' : 'a';
  await expectSessionDenied(`${tamperCookie.slice(0, -1)}${final}`, 'tampered session was accepted');

  await login(page);
  const restartSession = (await page.context().cookies()).find((cookie) => cookie.name === 'routrix_session');
  if (restartSession === undefined) throw new Error('owned restart session setup failed');
  await control('restart');
  await page.goto('/dashboard/playground');
  await expect(page).toHaveURL(/\/dashboard\/login$/);

  await login(page);
  const rotationSession = (await page.context().cookies()).find((cookie) => cookie.name === 'routrix_session');
  if (rotationSession === undefined) throw new Error('owned rotation session setup failed');
  await control('rotate');
  await page.goto('/dashboard/playground');
  await expect(page).toHaveURL(/\/dashboard\/login$/);
});

test('expired sessions are denied by the production server', async () => {
  const { cookie } = await apiLogin();
  await new Promise((resolvePromise) => setTimeout(resolvePromise, 61_000));
  await expectSessionDenied(cookie, 'expired session was accepted');
});

test('limiter locks at the threshold and an owned restart deterministically resets it', async () => {
  const headers: RawHeader[] = [['content-type', 'application/json'], ['origin', origin], ['sec-fetch-site', 'same-origin']];
  const statuses: number[] = [];
  for (let attempt = 0; attempt < 5; attempt += 1) statuses.push(await rawLoopbackRequest('/api/auth/login', 'POST', headers, JSON.stringify({ password: wrongPassword })));
  expect(statuses).toEqual([401, 401, 401, 401, 429]);
  requireStatus(await rawLoopbackRequest('/api/auth/login', 'POST', headers, JSON.stringify({ password })), 429, 'locked limiter accepted valid login');
  await control('restart');
  requireStatus(await rawLoopbackRequest('/api/auth/login', 'POST', headers, JSON.stringify({ password })), 200, 'owned restart did not reset limiter');
});

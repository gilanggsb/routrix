import { join, resolve } from 'node:path';
import { mkdir, writeFile } from 'node:fs/promises';
import { chromium } from '@playwright/test';
import { buildChromiumArgs } from './chromium-args.mjs';
import { ProductionAuthLauncher } from './production-auth-launcher.mjs';

const root = resolve(import.meta.dirname, '../../..');
const web = resolve(import.meta.dirname, '..');
const target = join(root, 'target', 'release');
const host = '127.0.0.1';
const port = Number(process.env.ROUTRIX_E2E_PORT ?? 20127);
const baseURL = `http://${host}:${port}`;

const launcher = new ProductionAuthLauncher({
  root,
  web,
  host,
  port,
  enablePersistence: true,
  healthURL: `${baseURL}/health`,
  sessionURL: `${baseURL}/api/auth/session`,
  readinessLine: `Routrix listening on ${baseURL}`,
  serverBinary: join(target, 'server'),
  provisionBinary: join(target, 'provision_test_auth'),
  browserBinary: chromium.executablePath(),
  browserArgs: buildChromiumArgs,
  buildCommand: join(web, 'node_modules', '.bin', 'vite'),
  buildArgs: ['build'],
  postBuildCommand: process.execPath,
  postBuildArgs: [join(web, 'scripts', 'write-csp-hashes.mjs')],
  cargoCommand: 'cargo',
  cargoArgs: ['build', '--release', '--offline', '--locked', '--bin', 'server', '--bin', 'provision_test_auth'],
  testCommand: process.execPath,
  testArgs: [join(web, 'node_modules', '@playwright', 'test', 'cli.js'), 'test', '--config', 'playwright.production.config.ts'],
  commandTimeoutMs: 150_000,
  startupTimeoutMs: 15_000,
  stopTimeoutMs: 5_000,
  controlTimeoutMs: 20_000,
  writeCredential: (path) => writeFile(path, 'routrix-owned-production-test-password', { mode: 0o600, flag: 'wx' }),
  writeOutputDirectory: (path) => mkdir(path, { mode: 0o700 }),
  testEnvironment: (controlDirectory, cdpEndpoint) => ({
    PATH: process.env.PATH,
    HOME: process.env.HOME,
    PLAYWRIGHT_NO_COPY_PROMPT: '1',
    PWTEST_FORCE_EXIT_TIMEOUT: '1000',
    ROUTRIX_CONTROL_DIR: controlDirectory,
    ROUTRIX_CDP_ENDPOINT: cdpEndpoint,
    ROUTRIX_E2E_PORT: String(port),
    ROUTRIX_TEST_CREDENTIAL_PATH: join(controlDirectory, 'credential.runtime'),
    ROUTRIX_PLAYWRIGHT_OUTPUT_DIR: join(controlDirectory, 'playwright-output')
  })
});

let signalExitCode = null;
const signalHandlers = new Map();
for (const signal of ['SIGINT', 'SIGTERM']) {
  const handler = () => {
    if (signalExitCode === null) signalExitCode = signal === 'SIGINT' ? 130 : 143;
    launcher.abort();
  };
  signalHandlers.set(signal, handler);
  process.on(signal, handler);
}

try {
  await launcher.run(210_000);
} catch (error) {
  process.exitCode = 1;
  console.error(`production auth E2E failed: ${error instanceof Error ? error.message : 'unknown'}`);
} finally {
  for (const [signal, handler] of signalHandlers) process.off(signal, handler);
  if (signalExitCode !== null) process.exitCode = signalExitCode;
}

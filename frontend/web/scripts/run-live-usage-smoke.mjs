import { dirname, join, resolve } from 'node:path';
import { cp, mkdir, writeFile } from 'node:fs/promises';
import { randomBytes } from 'node:crypto';
import { chromium } from '@playwright/test';
import { buildChromiumArgs } from './chromium-args.mjs';
import { ProductionAuthLauncher } from './production-auth-launcher.mjs';

const root = resolve(import.meta.dirname, '../../..');
const web = resolve(import.meta.dirname, '..');
const host = '127.0.0.1';
const port = Number(process.env.ROUTRIX_E2E_PORT ?? 20127);
const baseURL = `http://${host}:${port}`;
const password = randomBytes(32).toString('hex');
const tempParent = '/private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode';
const localCargoHome = '/Users/gilangbudi/.cargo';
const localToolchain = '/Users/gilangbudi/.rustup/toolchains/1.99.1-aarch64-apple-darwin';

function safeEnvironment(directory) {
  return {
    PATH: `${localToolchain}/bin:${dirname(process.execPath)}:/usr/bin:/bin:/usr/sbin:/sbin`,
    HOME: directory,
    XDG_CONFIG_HOME: join(directory, 'xdg-config'),
    XDG_CACHE_HOME: join(directory, 'xdg-cache'),
    XDG_DATA_HOME: join(directory, 'xdg-data'),
    CARGO_HOME: join(directory, 'cargo-home'),
    RUSTUP_HOME: join(directory, 'rustup-home'),
    CARGO_TARGET_DIR: join(directory, 'cargo-target'),
    CARGO_NET_OFFLINE: 'true',
    CARGO_TERM_COLOR: 'never',
    TMPDIR: directory,
    npm_config_offline: 'true',
    npm_config_cache: join(directory, 'npm-cache')
  };
}

const launcher = new ProductionAuthLauncher({
  root, web, host, port, tempParent, enablePersistence: true, enableControl: false,
  healthURL: `${baseURL}/health`, sessionURL: `${baseURL}/api/auth/session`,
  readinessLine: `Routrix listening on ${baseURL}`,
  serverBinary: join(root, 'target/release/server'),
  provisionBinary: join(root, 'target/release/provision_test_auth'),
  browserBinary: chromium.executablePath(), browserArgs: buildChromiumArgs,
  buildCommand: join(web, 'node_modules/.bin/vite'), buildArgs: ['build'],
  postBuildCommand: process.execPath, postBuildArgs: [join(web, 'scripts/write-csp-hashes.mjs')],
  cargoCommand: 'cargo', cargoArgs: ['build', '--release', '--offline', '--locked', '--workspace', '--bin', 'server', '--bin', 'provision_test_auth'], cargoDiagnostic: true,
  testCommand: process.execPath,
  testArgs: [join(web, 'node_modules/@playwright/test/cli.js'), 'test', '--config', 'playwright.live-usage.config.ts'],
  commandTimeoutMs: 600_000, startupTimeoutMs: 15_000, stopTimeoutMs: 5_000, controlTimeoutMs: 20_000,
  safeDiagnostics: true,
  childEnvironment: (directory) => safeEnvironment(directory),
  writeCredential: (path) => writeFile(path, password, { mode: 0o600, flag: 'wx' }),
  writeOutputDirectory: (path) => mkdir(path, { mode: 0o700 }),
  prepareChildEnvironment: async (directory) => {
    await mkdir(join(directory, 'cargo-home'), { mode: 0o700 });
    await cp(`${localCargoHome}/registry`, join(directory, 'cargo-home/registry'), { recursive: true, force: false, errorOnExist: true });
    await mkdir(join(directory, 'rustup-home'), { mode: 0o700 });
    launcher.options.serverBinary = join(directory, 'cargo-target/release/server');
    launcher.options.provisionBinary = join(directory, 'cargo-target/release/provision_test_auth');
  },
  testEnvironment: (directory, endpoint) => ({
    ...safeEnvironment(directory),
    PLAYWRIGHT_NO_COPY_PROMPT: '1', PWTEST_FORCE_EXIT_TIMEOUT: '1000',
    ROUTRIX_CONTROL_DIR: directory, ROUTRIX_CDP_ENDPOINT: endpoint, ROUTRIX_E2E_PORT: String(port),
    ROUTRIX_TEST_CREDENTIAL_PATH: join(directory, 'credential.runtime'),
    ROUTRIX_PLAYWRIGHT_OUTPUT_DIR: join(directory, 'playwright-output')
  })
});

for (const signal of ['SIGINT', 'SIGTERM']) {
  process.once(signal, () => { process.exitCode = 1; launcher.abort(); });
}
try {
  await launcher.run(720_000);
  console.log('Live usage smoke completed; owned resources cleaned.');
} catch (error) {
  const diagnostic = /^(?:port preflight|temporary root|web build|cargo build|missing config|provision|runtime credential|test output directory|server|control|worker monitor|browser|test): (?:failed|port unavailable|exit \d+(?:; first-line category (?:toolchain-unavailable|dependency-unavailable|manifest-unavailable|unclassified)|; phase (?:connect|unauth|login|csrf|export|import|api|dashboard|complete|unknown)(?:; failure response-headers-timeout)?)?|timeout phase (?:connect|unauth|login|csrf|export|import|api|dashboard|complete|unknown)(?:; failure response-headers-timeout)?)$/.test(error?.message ?? '')
    ? error.message : 'cleanup or launcher failed';
  console.error(`Live usage smoke failed: ${diagnostic}`);
  process.exitCode = 1;
}

import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { chromium } from '@playwright/test';
import { buildChromiumArgs } from './chromium-args.mjs';
import { ProductionAuthLauncher } from './production-auth-launcher.mjs';

const web = await realpath(new URL('..', import.meta.url).pathname);
const root = await realpath(await mkdtemp(join(tmpdir(), 'routrix-runner-safety-')));
const valuePath = join(root, 'runtime-value');
const outputDir = join(root, 'playwright-output');
const profileDir = join(root, 'browser-profile');
const sentinel = `NON_AUTH_${Date.now()}_${process.pid}`;

const launcher = new ProductionAuthLauncher({
  root: web,
  web,
  host: '127.0.0.1',
  port: 20127,
  browserBinary: chromium.executablePath(),
  browserArgs: buildChromiumArgs,
  commandTimeoutMs: 30_000,
  startupTimeoutMs: 15_000,
  stopTimeoutMs: 5_000,
  controlTimeoutMs: 5_000,
  tempParent: root,
  testEnvironment: () => ({})
});

const signalHandler = () => launcher.abort();
process.on('SIGINT', signalHandler);
process.on('SIGTERM', signalHandler);

let output = Buffer.alloc(0);
let code = null;
try {
  await writeFile(valuePath, sentinel, { mode: 0o600, flag: 'wx' });
  await mkdir(outputDir, { mode: 0o700 });
  await launcher.startBrowser(profileDir);
  const child = launcher.spawnOwned(
    process.execPath,
    [join(web, 'node_modules', '@playwright', 'test', 'cli.js'), 'test', '--config', 'playwright.safety.config.ts'],
    {
      cwd: web,
      env: {
        PATH: process.env.PATH,
        HOME: process.env.HOME,
        PLAYWRIGHT_NO_COPY_PROMPT: '1',
        PWTEST_FORCE_EXIT_TIMEOUT: '1000',
        ROUTRIX_CDP_ENDPOINT: launcher.cdpEndpoint,
        ROUTRIX_SAFETY_VALUE_PATH: valuePath,
        ROUTRIX_PLAYWRIGHT_OUTPUT_DIR: outputDir
      },
      stdio: ['ignore', 'pipe', 'pipe']
    }
  );
  const append = (chunk) => {
    if (output.length < 262144) output = Buffer.concat([output, chunk.subarray(0, 262144 - output.length)]);
  };
  child.stdout.on('data', append);
  child.stderr.on('data', append);
  try {
    code = await new Promise((resolve, reject) => {
      let timer;
      const onAbort = () => reject(new Error('runner probe aborted'));
      const cleanupListeners = () => {
        clearTimeout(timer);
        child.stdout.off('data', append);
        child.stderr.off('data', append);
        child.stdout.resume();
        child.stderr.resume();
        launcher.signal.removeEventListener('abort', onAbort);
      };
      timer = setTimeout(() => { launcher.abort(); cleanupListeners(); reject(new Error('runner probe timed out')); }, 30_000);
      if (launcher.signal.aborted) { cleanupListeners(); return reject(new Error('runner probe aborted')); }
      launcher.signal.addEventListener('abort', onAbort, { once: true });
      child.once('error', () => { cleanupListeners(); reject(new Error('runner probe failed to start')); });
      child.once('exit', (exitCode) => { cleanupListeners(); resolve(exitCode); });
    });
  } finally {
    await launcher.stopOwnedChild(child);
  }

  assert.notEqual(code, 0, 'runner probe unexpectedly passed');
  assert.equal(output.includes(Buffer.from(sentinel)), false, 'runtime sentinel leaked to runner output');
  let artifactCount = 0;
  let forbiddenCount = 0;
  async function scan(directory) {
    for (const entry of await readdir(directory, { withFileTypes: true }).catch(() => [])) {
      const path = join(directory, entry.name);
      if (entry.isDirectory()) await scan(path);
      else {
        artifactCount += 1;
        const lower = entry.name.toLowerCase();
        if (lower.endsWith('.zip') || lower.endsWith('.har') || lower.endsWith('.png') || lower.endsWith('.webm')) forbiddenCount += 1;
        assert.equal((await readFile(path)).includes(Buffer.from(sentinel)), false, 'runtime sentinel leaked to artifact');
      }
    }
  }
  await scan(outputDir);
  assert.equal(forbiddenCount, 0, 'forbidden Playwright artifact created');
  assert.ok(artifactCount >= 1, 'runner failure artifact was not inspected');
  await launcher.cleanup();
  await rm(root, { recursive: true, force: true });
  assert.equal((await readdir(root).catch(() => [])).length, 0, 'owned runner output cleanup failed');
  console.log(`runner failure secrecy: 1 expected failure verified; artifacts=${artifactCount}; forbidden=${forbiddenCount}; cleanup=1`);
} finally {
  process.off('SIGINT', signalHandler);
  process.off('SIGTERM', signalHandler);
  await launcher.cleanup().catch(() => {});
  await rm(root, { recursive: true, force: true });
}

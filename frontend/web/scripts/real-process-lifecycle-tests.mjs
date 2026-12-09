import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { mkdtemp, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises';
import { basename, join } from 'node:path';
import { tmpdir } from 'node:os';
import { pathToFileURL } from 'node:url';
import { chromium } from '@playwright/test';
import { buildChromiumArgs } from './chromium-args.mjs';
import { ProductionAuthLauncher } from './production-auth-launcher.mjs';

const require = createRequire(import.meta.url);
const playwrightUrl = pathToFileURL(require.resolve('playwright')).href;

function options(parent) {
  return {
    root: parent, web: parent, host: '127.0.0.1', port: 20127,
    commandTimeoutMs: 2000, startupTimeoutMs: 5000, stopTimeoutMs: 150, controlTimeoutMs: 100,
    tempParent: parent, writeCredential: async () => {}, testEnvironment: () => ({})
  };
}

function exists(pid) {
  try { process.kill(pid, 0); return true; } catch (error) { return error?.code !== 'ESRCH'; }
}

async function directHandleCase(termResistant) {
  const parent = await realpath(await mkdtemp(join(tmpdir(), 'routrix-real-direct-')));
  const launcher = new ProductionAuthLauncher(options(parent));
  try {
    const code = `${termResistant ? "process.on('SIGTERM',()=>{});" : ''}setTimeout(()=>{},600);`;
    const cmd = launcher.runCommand(process.execPath, ['-e', code]);
    setTimeout(() => launcher.abort(), 20);
    await assert.rejects(cmd);
    await launcher.cleanup();
    assert.equal(launcher.children.size, 0, 'direct child remains');
    assert.equal(launcher.stopping.size, 0, 'direct stopping remains');
  } finally {
    await launcher.cleanup().catch(() => {});
    await rm(parent, { recursive: true, force: true });
  }
}

async function abortCase(mode) {
  const parent = await realpath(await mkdtemp(join(tmpdir(), 'routrix-real-abort-')));
  const opts = options(parent);
  if (mode === 'timeout') opts.commandTimeoutMs = 40;
  const launcher = new ProductionAuthLauncher(opts);
  try {
    const started = Date.now();
    const command = launcher.runCommand(process.execPath, ['-e', 'setTimeout(()=>{},600)']);
    if (mode === 'signal') setTimeout(() => launcher.abort(), 20);
    await assert.rejects(command);
    await launcher.cleanup();
    const elapsed = Date.now() - started;
    assert.ok(elapsed < 500, `${mode} abort was not prompt`);
    assert.equal(launcher.children.size, 0, `${mode} child remains`);
    assert.equal(launcher.stopping.size, 0, `${mode} stopping remains`);
    return elapsed;
  } finally {
    await launcher.cleanup().catch(() => {});
    await rm(parent, { recursive: true, force: true });
  }
}

async function concurrentTeardownCase() {
  const parent = await realpath(await mkdtemp(join(tmpdir(), 'routrix-real-concurrent-')));
  const launcher = new ProductionAuthLauncher(options(parent));
  try {
    const child = launcher.spawnOwned(process.execPath, ['-e', "process.on('SIGTERM',()=>{});setTimeout(()=>{},1000);"]);
    await Promise.all([launcher.stopOwnedChild(child), launcher.stopOwnedChild(child)]);
    assert.equal(launcher.children.size, 0, 'concurrent child remains');
    assert.equal(launcher.stopping.size, 0, 'concurrent stopping remains');
    await launcher.cleanup();
  } finally {
    await launcher.cleanup().catch(() => {});
    await rm(parent, { recursive: true, force: true });
  }
}

async function failedCliGracefulShutdownCase() {
  const parent = await realpath(await mkdtemp(join(tmpdir(), 'routrix-real-cli-fail-')));
  const opts = {
    ...options(parent),
    commandTimeoutMs: 5000,
    startupTimeoutMs: 10_000,
    stopTimeoutMs: 300,
    browserBinary: chromium.executablePath(),
    browserArgs: buildChromiumArgs
  };
  const launcher = new ProductionAuthLauncher(opts);
  try {
    await launcher.createOwnedRoot();
    await launcher.startWorkerMonitor();
    await launcher.startBrowser(join(launcher.ownedRoot, 'browser-profile'));
    const browserPid = launcher.browser.pid;
    const workerPidFile = join(parent, 'worker.pid');
    const workerScript = join(parent, 'worker.mjs');
    const cliScript = join(parent, 'cli.mjs');
    const workerCode = [
      "import { readFileSync, writeFileSync } from 'node:fs';",
      "import { createConnection } from 'node:net';",
      `import playwrightPkg from ${JSON.stringify(playwrightUrl)};`,
      "const { chromium } = playwrightPkg;",
      `writeFileSync(${JSON.stringify(workerPidFile)}, String(process.pid));`,
      "const [portLine, nonce] = readFileSync(process.env.ROUTRIX_WORKER_ENDPOINT, 'utf8').trim().split('\\n');",
      "const sock = createConnection({ host: '127.0.0.1', port: Number(portLine) });",
      "await new Promise((resolve, reject) => { sock.once('connect', () => { sock.write(`${nonce}\\n`, (e) => e ? reject(e) : resolve()); }); sock.once('error', reject); });",
      "const browser = await chromium.connectOverCDP(process.env.ROUTRIX_CDP_ENDPOINT);",
      "process.on('disconnect', async () => { await browser.close().catch(() => {}); sock.destroy(); process.exit(0); });",
      "setInterval(() => {}, 1000);"
    ].join('\n');
    const cliCode = [
      "import { fork } from 'node:child_process';",
      "process.on('SIGTERM', () => {});",
      `fork(${JSON.stringify(workerScript)}, { detached: false, env: process.env });`,
      "setInterval(() => {}, 1000);"
    ].join('\n');
    await writeFile(workerScript, workerCode);
    await writeFile(cliScript, cliCode);

    const runPromise = launcher.runCommand(process.execPath, [cliScript], {
      cwd: join(import.meta.dirname, '..'),
      stdio: ['ignore', 'ignore', 'inherit'],
      env: {
        PATH: process.env.PATH,
        HOME: process.env.HOME,
        ROUTRIX_WORKER_ENDPOINT: join(launcher.ownedRoot, 'worker.endpoint'),
        ROUTRIX_CDP_ENDPOINT: launcher.cdpEndpoint
      }
    });
    runPromise.catch(() => {});
    const deadlineWait = Date.now() + 5000;
    while (launcher.workerSockets.size === 0 && Date.now() < deadlineWait) {
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    assert.equal(launcher.workerSockets.size, 1, 'owned worker did not connect');
    launcher.abort();
    await assert.rejects(runPromise);
    await launcher.cleanup();

    const workerPid = Number(await readFile(workerPidFile, 'utf8'));
    assert.equal(exists(workerPid), false, 'owned worker survived failed CLI graceful shutdown');
    assert.equal(exists(browserPid), false, 'owned Chromium survived failed CLI graceful shutdown');
    assert.equal(launcher.children.size, 0, 'owned children remain after failed CLI graceful shutdown');
    assert.equal(launcher.workerSockets.size, 0, 'owned worker sockets remain');
    assert.equal((await readdir(parent)).includes(basename(launcher.ownedRoot)), false, 'ownedRoot remains');
  } finally {
    await launcher.cleanup().catch(() => {});
    await rm(parent, { recursive: true, force: true });
  }
}

if (process.platform === 'win32') throw new Error('real process lifecycle tests require Unix');
await directHandleCase(false);
await directHandleCase(true);
const timeoutMs = await abortCase('timeout');
const signalMs = await abortCase('signal');
await concurrentTeardownCase();
await failedCliGracefulShutdownCase();
console.log(`real process lifecycle: 6 passed; timeout=${timeoutMs}ms; signal=${signalMs}ms`);

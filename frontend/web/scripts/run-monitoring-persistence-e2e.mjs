import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const root = resolve(import.meta.dirname, '../../..');
const web = resolve(import.meta.dirname, '..');
const target = join(root, 'target', 'release');
const serverBinary = join(target, 'server');
const provisionBinary = join(target, 'provision_test_auth');
const password = 'routrix-owned-production-test-password';
const screenshotDir = process.env.ROUTRIX_SCREENSHOT_DIR ?? '';

function findFreePort() {
  return new Promise((resolvePort, reject) => {
    const probe = createServer();
    probe.unref();
    probe.once('error', reject);
    probe.listen({ host: '127.0.0.1', port: 0, exclusive: true }, () => {
      const address = probe.address();
      const port = typeof address === 'object' && address ? address.port : 0;
      probe.close((err) => (err ? reject(err) : resolvePort(port)));
    });
  });
}

function runSync(command, args, options = {}) {
  return new Promise((resolveRun, reject) => {
    const child = spawn(command, args, {
      cwd: options.cwd ?? root,
      env: options.env ?? process.env,
      stdio: options.stdio ?? 'inherit',
      detached: false
    });
    child.once('error', reject);
    child.once('close', (code, signal) => {
      if (code === 0 && signal === null) resolveRun();
      else reject(new Error(`${command} exited ${code ?? signal}`));
    });
  });
}

async function startServer(authConfig, dataDir, keyFile, port) {
  const child = spawn(
    serverBinary,
    ['--auth-config', authConfig, '--data-dir', dataDir, '--key-file', keyFile, '--bind', `127.0.0.1:${port}`],
    { cwd: root, stdio: ['ignore', 'pipe', 'pipe'], detached: false }
  );
  let output = '';
  const ready = new Promise((resolveReady, reject) => {
    const timer = setTimeout(() => reject(new Error('server startup timed out')), 15_000);
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk) => {
      output += chunk;
      if (output.includes(`Routrix listening on http://127.0.0.1:${port}`)) {
        clearTimeout(timer);
        resolveReady();
      }
    });
    child.stderr.setEncoding('utf8');
    child.stderr.on('data', (chunk) => { output += chunk; });
    child.once('exit', (code, signal) => {
      clearTimeout(timer);
      reject(new Error(`server exited before ready: ${code ?? signal}`));
    });
  });
  try {
    await ready;
    return child;
  } catch (err) {
    child.kill('SIGKILL');
    throw err;
  }
}

async function stopServer(child) {
  if (!child || child.exitCode !== null || child.signalCode !== null) return;
  const exited = new Promise((resolveExit) => child.once('exit', resolveExit));
  child.kill('SIGTERM');
  const timer = setTimeout(() => {
    if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
  }, 8_000);
  await exited;
  clearTimeout(timer);
}

function seedCheckpoint(dataDir) {
  const now = Date.now();
  const dbPath = join(dataDir, 'db', 'data.sqlite');
  const db = new DatabaseSync(dbPath);
  const value = JSON.stringify({
    version: 1,
    savedAtMs: now,
    recent: [{
      model: 'gpt-4o',
      completedAtMs: now - 5_000,
      outcome: 'completed',
      stages: [
        { event: 'received', elapsedMs: 0, deltaMs: 0 },
        { event: 'completed', elapsedMs: 120, deltaMs: 120 }
      ]
    }],
    buckets: { firstEpoch: 0, peaks: [], models: [], gaps: [] },
    health: []
  });
  db.prepare(
    "INSERT OR REPLACE INTO kv(scope, key, value) VALUES ('monitoring', 'checkpoint.v1', ?)"
  ).run(value);
  db.close();
}

function readCheckpointRow(dataDir) {
  const dbPath = join(dataDir, 'db', 'data.sqlite');
  const db = new DatabaseSync(dbPath);
  const row = db
    .prepare("SELECT value FROM kv WHERE scope='monitoring' AND key='checkpoint.v1'")
    .get();
  db.close();
  return row ? String(row.value) : null;
}

const ownRoot = await realpath(await mkdtemp(join(tmpdir(), 'routrix-mon-persist-')));
let server = null;
try {
  const port = await findFreePort();
  const baseURL = `http://127.0.0.1:${port}`;
  const authConfig = join(ownRoot, 'auth.config');
  const keyFile = join(ownRoot, 'external.key');
  const dataDir = join(ownRoot, 'data');
  const credentialPath = join(ownRoot, 'credential.runtime');
  const outputDir = join(ownRoot, 'playwright-output');
  await mkdir(dataDir, { mode: 0o700 });
  await mkdir(outputDir, { mode: 0o700 });
  await writeFile(credentialPath, password, { mode: 0o600, flag: 'wx' });

  await runSync('cargo', [
    'build', '--release', '--offline', '--locked', '--bin', 'server', '--bin', 'provision_test_auth'
  ]);
  await runSync(provisionBinary, [authConfig, '--key-file', keyFile, '--origin', baseURL]);

  const runPhase = async (phase) => {
    await runSync(
      process.execPath,
      [join(web, 'node_modules', '@playwright', 'test', 'cli.js'), 'test', '--config', 'playwright.monitoring-persistence.config.ts'],
      {
        cwd: web,
        env: {
          ...process.env,
          PLAYWRIGHT_NO_COPY_PROMPT: '1',
          ROUTRIX_BASE_URL: baseURL,
          ROUTRIX_MONITORING_PHASE: phase,
          ROUTRIX_TEST_CREDENTIAL_PATH: credentialPath,
          ROUTRIX_PLAYWRIGHT_OUTPUT_DIR: outputDir,
          ROUTRIX_SCREENSHOT_DIR: screenshotDir
        }
      }
    );
  };

  // Phase 1: default values, Off cancel, save 1m/72h, General Settings doesn't overwrite, live SSE, screenshots.
  server = await startServer(authConfig, dataDir, keyFile, port);
  await runPhase('phase1');
  await stopServer(server);
  server = null;

  // Seed a synthetic recent checkpoint to prove restart -> restore -> clear -> restart.
  seedCheckpoint(dataDir);

  // Phase 2: restart restores policy & recent history; Clear cancel preserves; Confirm clear deletes.
  server = await startServer(authConfig, dataDir, keyFile, port);
  await runPhase('phase2');
  await stopServer(server);
  server = null;

  const afterClearRow = readCheckpointRow(dataDir);
  if (afterClearRow !== null) {
    const parsed = JSON.parse(afterClearRow);
    if (!Array.isArray(parsed.recent) || parsed.recent.length !== 0) {
      throw new Error('cleared recent requests remained in checkpoint after Clear + shutdown');
    }
  }

  // Phase 3: after restart stays empty; Confirm Off deletes disk checkpoint while SSE stays active.
  server = await startServer(authConfig, dataDir, keyFile, port);
  await runPhase('phase3');
  await stopServer(server);
  server = null;

  if (readCheckpointRow(dataDir) !== null) {
    throw new Error('checkpoint row existed while persistence was Off');
  }

  console.log('Monitoring persistence E2E passed (3 phases across real restarts).');
} finally {
  if (server) await stopServer(server);
  await rm(ownRoot, { recursive: true, force: true });
}

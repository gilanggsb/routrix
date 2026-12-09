import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { mkdtemp, readdir, realpath, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { PassThrough } from 'node:stream';
import { ProductionAuthLauncher } from './production-auth-launcher.mjs';

class SyntheticChild extends EventEmitter {
  constructor(pid) {
    super();
    this.pid = pid;
    this.exitCode = null;
    this.signalCode = null;
    this.stdout = new PassThrough();
    this.stderr = new PassThrough();
  }
  finish(signal = 'SIGTERM') {
    if (this.exitCode !== null || this.signalCode !== null) return;
    this.signalCode = signal;
    this.emit('exit', null, signal);
  }
}

function syntheticOptions(parent, withBrowser = false) {
  return {
    root: parent, web: parent, host: '127.0.0.1', port: 20127,
    healthURL: 'http://127.0.0.1:20127/health', sessionURL: 'http://127.0.0.1:20127/api/auth/session',
    readinessLine: 'READY', serverBinary: 'server', provisionBinary: 'provision',
    browserBinary: withBrowser ? 'chromium' : undefined,
    browserArgs: () => [],
    buildCommand: 'build', buildArgs: [], cargoCommand: 'cargo', cargoArgs: [], testCommand: 'test', testArgs: [],
    commandTimeoutMs: 50, startupTimeoutMs: 50, stopTimeoutMs: 20, controlTimeoutMs: 50,
    tempParent: parent,
    writeCredential: async () => {},
    writeOutputDirectory: async () => {},
    testEnvironment: () => ({})
  };
}

async function caseRun(name, phase) {
  const parent = await realpath(await mkdtemp(join(tmpdir(), 'routrix-launcher-fault-parent-')));
  const launcher = new ProductionAuthLauncher(syntheticOptions(parent, phase === 'browser'));
  let nextPid = 50000;
  const signalsSent = [];
  launcher.requirePortFree = async () => launcher.checkActive();
  launcher.spawnOwned = function(command) {
    this.checkActive();
    const child = new SyntheticChild(nextPid++);
    this.children.add(child);
    child.once('exit', () => this.children.delete(child));
    if (phase === 'startup' && command === 'server') queueMicrotask(() => this.abort());
    if (phase === 'browser' && command === 'chromium') queueMicrotask(() => this.abort());
    return child;
  };
  launcher.signalOwned = function(child, signal) {
    signalsSent.push({ pid: child.pid, signal });
    child.finish(signal);
  };
  launcher.runCommand = async function(command) {
    this.checkActive();
    if ((phase === 'provision' && command === 'provision') || (phase === 'test' && command === 'test')) this.abort();
    this.checkActive();
  };
  launcher.startServer = async function() {
    this.checkActive();
    const child = this.spawnOwned('server');
    this.server = child;
    if (phase === 'startup') await new Promise((_, reject) => this.signal.addEventListener('abort', () => reject(new Error('aborted')), { once: true }));
    this.checkActive();
  };
  launcher.startBrowser = async function() {
    this.checkActive();
    const child = this.spawnOwned('chromium');
    this.browser = child;
    if (phase === 'browser') await new Promise((_, reject) => this.signal.addEventListener('abort', () => reject(new Error('aborted')), { once: true }));
    this.checkActive();
  };
  launcher.verifyMissingConfig = async () => {};
  launcher.startControl = async function(configPath) {
    this.checkActive();
    if (phase === 'control') {
      const operation = this.control('rotate', configPath);
      this.trackTask(operation);
      this.controlQueue = operation.catch(() => {});
      this.abort();
      await operation;
    }
  };
  launcher.startWorkerMonitor = async () => {};
  launcher.control = async function() { this.checkActive(); await Promise.resolve(); this.checkActive(); };
  let failed = false;
  try { await launcher.run(100); } catch { failed = true; }
  assert.equal(failed, true, `${name}: expected failure`);
  assert.equal(launcher.children.size, 0, `${name}: child remains`);
  assert.equal(launcher.stopping.size, 0, `${name}: stopping remains`);
  assert.equal(launcher.tasks.size, 0, `${name}: task remains`);
  assert.equal(launcher.controlServer, null, `${name}: listener remains`);
  assert.equal(launcher.workerServer, null, `${name}: worker listener remains`);
  assert.equal(launcher.sockets.size, 0, `${name}: socket remains`);
  assert.equal(launcher.workerSockets.size, 0, `${name}: worker socket remains`);
  assert.equal(launcher.allWorkerSockets.size, 0, `${name}: unauthenticated worker socket remains`);
  assert.equal((await readdir(parent)).length, 0, `${name}: temp remains`);
  await rm(parent, { recursive: true, force: true });
}

async function singleFlightCase() {
  const parent = await realpath(await mkdtemp(join(tmpdir(), 'routrix-launcher-singleflight-')));
  const launcher = new ProductionAuthLauncher(syntheticOptions(parent));
  const child = new SyntheticChild(51000);
  launcher.children.add(child);
  child.once('exit', () => launcher.children.delete(child));
  let termCalls = 0;
  launcher.signalOwned = function(target, signal) {
    assert.equal(target, child);
    if (signal === 'SIGTERM') {
      termCalls += 1;
      setTimeout(() => child.finish('SIGTERM'), 5);
    }
  };
  await Promise.all([launcher.stopOwnedChild(child), launcher.stopOwnedChild(child)]);
  assert.equal(termCalls, 1, 'concurrent stopOwnedChild must signal SIGTERM once');
  assert.equal(launcher.children.size, 0, 'single-flight child remains');
  assert.equal(launcher.stopping.size, 0, 'single-flight stopping remains');
  await rm(parent, { recursive: true, force: true });
}

for (const phase of ['startup', 'browser', 'provision', 'control', 'test']) await caseRun(phase, phase);
await singleFlightCase();
console.log('launcher fault injection: 6 passed');

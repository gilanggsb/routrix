import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { createServer } from 'node:net';
import { lstat, mkdir, mkdtemp, realpath, rename, rm, writeFile } from 'node:fs/promises';
import { join, sep } from 'node:path';
import { tmpdir } from 'node:os';

export class LauncherAbortError extends Error {
  constructor() {
    super('owned launcher aborted');
  }
}

function delay(milliseconds, signal) {
  return new Promise((resolve, reject) => {
    if (signal.aborted) return reject(new LauncherAbortError());
    const timer = setTimeout(resolve, milliseconds);
    signal.addEventListener('abort', () => {
      clearTimeout(timer);
      reject(new LauncherAbortError());
    }, { once: true });
  });
}

function deadline(promise, milliseconds, onTimeout) {
  let timer;
  const timeoutError = new Error('owned operation timed out');
  return Promise.race([
    promise,
    new Promise((_, reject) => {
      timer = setTimeout(() => {
        onTimeout?.();
        reject(timeoutError);
      }, milliseconds);
    })
  ]).finally(() => clearTimeout(timer));
}

export class ProductionAuthLauncher {
  constructor(options) {
    this.options = options;
    this.controller = new AbortController();
    this.children = new Set();
    this.erroredChildren = new WeakSet();
    this.stopping = new Map();
    this.tasks = new Set();
    this.sockets = new Set();
    this.workerSockets = new Set();
    this.allWorkerSockets = new Set();
    this.controlQueue = Promise.resolve();
    this.server = null;
    this.browser = null;
    this.cdpEndpoint = null;
    this.controlServer = null;
    this.workerServer = null;
    this.ownedRoot = null;
    this.cleaning = null;
    this.dataDir = null;
    this.keyFile = null;
    this.keyProvisioned = false;
    this.testPhase = null;
    this.testFailure = null;
  }

  get signal() { return this.controller.signal; }
  get controlDirectory() { return this.ownedRoot; }

  checkActive() {
    if (this.signal.aborted) throw new LauncherAbortError();
  }

  trackTask(promise) {
    this.tasks.add(promise);
    promise.finally(() => this.tasks.delete(promise)).catch(() => {});
    return promise;
  }

  abort() {
    if (!this.signal.aborted) this.controller.abort();
  }

  isChildAlive(child) {
    return child.exitCode === null && child.signalCode === null && !this.erroredChildren.has(child);
  }

  spawnOwned(command, args, options = {}) {
    this.checkActive();
    const child = spawn(command, args, {
      cwd: options.cwd,
      env: options.env ?? (this.options.childEnvironment && this.options.childEnvironment(this.ownedRoot)),
      stdio: options.stdio ?? ['ignore', 'ignore', 'ignore'],
      detached: false
    });
    this.children.add(child);
    child.once('exit', () => {
      this.children.delete(child);
    });
    child.once('error', () => {
      if (child.pid === undefined || !this.isChildAlive(child)) {
        this.erroredChildren.add(child);
        this.children.delete(child);
      }
    });
    if (this.signal.aborted) {
      void this.stopOwnedChild(child);
      throw new LauncherAbortError();
    }
    return child;
  }

  signalOwned(child, signal) {
    if (!this.children.has(child)) throw new Error('refusing to stop an untracked process');
    if (!this.isChildAlive(child)) return;
    child.kill(signal);
  }

  async waitForExit(child, milliseconds) {
    if (!this.isChildAlive(child)) return true;
    return deadline(new Promise((resolve) => child.once('exit', resolve)), milliseconds).then(() => true, () => false);
  }

  async stopOwnedChild(child) {
    if (!child) return;
    const active = this.stopping.get(child);
    if (active) return active;
    const task = (async () => {
      if (!this.children.has(child) || !this.isChildAlive(child)) {
        this.children.delete(child);
        return;
      }
      this.signalOwned(child, 'SIGTERM');
      if (await this.waitForExit(child, this.options.stopTimeoutMs)) {
        this.children.delete(child);
        return;
      }
      if (this.isChildAlive(child)) this.signalOwned(child, 'SIGKILL');
      if (await this.waitForExit(child, this.options.stopTimeoutMs)) {
        this.children.delete(child);
        return;
      }
      throw new Error('owned child cleanup timed out');
    })().finally(() => {
      this.stopping.delete(child);
    });
    this.stopping.set(child, task);
    return task;
  }

  async runCommand(command, args, options = {}) {
    this.checkActive();
    const child = this.spawnOwned(command, args, options);
    let diagnostic = 'unclassified';
    if (options.testDiagnostic) {
      for (const stream of [child.stdout, child.stderr]) {
        let buffer = '';
        stream.setEncoding('utf8');
        stream.on('data', (chunk) => {
          buffer = (buffer + chunk).slice(-8192);
          const matches = [...buffer.matchAll(/ROUTRIX_SMOKE_PHASE:(connect|unauth|login|csrf|export|import|api|dashboard|complete)\b/g)];
          if (matches.length) this.testPhase = matches.at(-1)[1];
          if (buffer.includes('ROUTRIX_SMOKE_FAILURE:response-headers-timeout')) this.testFailure = 'response-headers-timeout';
        });
      }
    }
    if (options.cargoDiagnostic && child.stderr) {
      let firstLine = '';
      let complete = false;
      child.stderr.setEncoding('utf8');
      child.stderr.on('data', (chunk) => {
        if (complete) return;
        firstLine = (firstLine + chunk).slice(0, 4096);
        const newline = firstLine.indexOf('\n');
        if (newline === -1 && firstLine.length < 4096) return;
        complete = true;
        const diagnosticLine = newline === -1 ? firstLine : firstLine.slice(0, newline);
        if (/no default toolchain configured|no default is configured|toolchain .* is not installed|rustc .* is not supported/i.test(diagnosticLine)) diagnostic = 'toolchain-unavailable';
        else if (/no matching package named|failed to download|offline mode/i.test(diagnosticLine)) diagnostic = 'dependency-unavailable';
        else if (/could not find `Cargo.toml`|manifest path .* does not exist/i.test(diagnosticLine)) diagnostic = 'manifest-unavailable';
      });
    }
    let timedOut = false;
    let cancel;
    const abortPromise = new Promise((_, reject) => {
      cancel = () => reject(new LauncherAbortError());
      if (this.signal.aborted) cancel();
      else this.signal.addEventListener('abort', cancel, { once: true });
    });
    const exited = new Promise((resolve, reject) => {
      child.once('error', () => reject(new Error('owned command failed to start')));
      child.once('close', (code, signal) => {
        if (code === 0 && signal === null) resolve();
        else reject(new Error(code === null ? 'owned command terminated by signal' : `owned command exited ${code}${options.cargoDiagnostic ? ` (${diagnostic})` : ''}${options.testDiagnostic ? ` (phase ${this.testPhase ?? 'unknown'}${this.testFailure ? `; failure ${this.testFailure}` : ''})` : ''}`));
      });
    });
    try {
      await deadline(Promise.race([exited, abortPromise]), this.options.commandTimeoutMs, () => {
        timedOut = true;
        this.abort();
      });
      this.checkActive();
    } catch (error) {
      if (timedOut && options.testDiagnostic) {
        throw new Error(`owned test timed out (phase ${this.testPhase ?? 'unknown'}${this.testFailure ? `; failure ${this.testFailure}` : ''})`);
      }
      throw error;
    } finally {
      if (cancel) this.signal.removeEventListener('abort', cancel);
      await this.stopOwnedChild(child);
    }
  }

  async requirePortFree() {
    this.checkActive();
    const free = await new Promise((resolve, reject) => {
      const probe = createServer();
      probe.unref();
      probe.once('error', (error) => {
        if (error?.code === 'EADDRINUSE' || error?.code === 'EACCES') resolve(false);
        else reject(new Error('canonical port preflight failed'));
      });
      probe.listen({ host: this.options.host, port: this.options.port, exclusive: true }, () => {
        probe.close((error) => error ? reject(new Error('canonical port preflight failed')) : resolve(true));
      });
    });
    this.checkActive();
    if (!free) throw new Error('canonical port unavailable');
  }

  async createOwnedRoot() {
    this.checkActive();
    const parent = await realpath(this.options.tempParent ?? tmpdir());
    this.checkActive();
    this.ownedRoot = await realpath(await mkdtemp(join(parent, 'routrix-production-auth-')));
    this.checkActive();
    await this.options.prepareChildEnvironment?.(this.ownedRoot);
    this.checkActive();
  }

  async waitForChildLine(child, stream, { maxBytes, matchLine, invalidError, startError, exitError }) {
    let buffered = '';
    let onData;
    let onError;
    let onExit;
    let onAbort;
    const output = new Promise((resolve, reject) => {
      stream.setEncoding('utf8');
      onData = (chunk) => {
        if (buffered.length + chunk.length > maxBytes) return reject(new Error(invalidError));
        buffered += chunk;
        let newline;
        while ((newline = buffered.indexOf('\n')) !== -1) {
          const line = buffered.slice(0, newline).replace(/\r$/, '');
          buffered = buffered.slice(newline + 1);
          const matched = matchLine(line);
          if (matched !== null) return resolve(matched);
        }
      };
      onError = () => reject(new Error(startError));
      onExit = () => reject(new Error(exitError));
      onAbort = () => reject(new LauncherAbortError());
      stream.on('data', onData);
      child.once('error', onError);
      child.once('exit', onExit);
      if (this.signal.aborted) onAbort();
      else this.signal.addEventListener('abort', onAbort, { once: true });
    });
    try {
      const value = await deadline(output, this.options.startupTimeoutMs, () => this.abort());
      this.checkActive();
      return value;
    } finally {
      if (onData) stream.off('data', onData);
      if (onError) child.off('error', onError);
      if (onExit) child.off('exit', onExit);
      if (onAbort) this.signal.removeEventListener('abort', onAbort);
      stream.resume();
    }
  }

  async waitForReadiness(child) {
    await this.waitForChildLine(child, child.stdout, {
      maxBytes: 4096,
      matchLine: (line) => line === this.options.readinessLine ? true : null,
      invalidError: 'owned readiness invalid',
      startError: 'owned server failed to start',
      exitError: 'owned server exited before readiness'
    });
  }

  async waitForHealth(child) {
    const end = Date.now() + this.options.startupTimeoutMs;
    while (Date.now() < end) {
      this.checkActive();
      if (this.server !== child || !this.isChildAlive(child)) throw new Error('owned server exited');
      try {
        const response = await fetch(this.options.healthURL, { signal: AbortSignal.timeout(500) });
        if (response.status === 200) return;
      } catch {}
      await delay(50, this.signal);
    }
    this.abort();
    throw new Error('owned health timed out');
  }

  async startServer(configPath) {
    this.checkActive();
    await this.requirePortFree();
    this.checkActive();
    const args = ['--auth-config', configPath, '--bind', `${this.options.host}:${this.options.port}`];
    if (this.options.enablePersistence && this.keyProvisioned && this.dataDir && this.keyFile) {
      args.push('--data-dir', this.dataDir, '--key-file', this.keyFile);
    }
    const child = this.spawnOwned(this.options.serverBinary, args, {
      cwd: this.options.root,
      env: this.options.childEnvironment?.(this.ownedRoot),
      stdio: ['ignore', 'pipe', 'ignore']
    });
    this.server = child;
    try {
      await this.waitForReadiness(child);
      await this.waitForHealth(child);
      this.checkActive();
    } catch (error) {
      await this.stopServer();
      throw error;
    }
  }

  async stopServer() {
    const child = this.server;
    this.server = null;
    if (child) await this.stopOwnedChild(child);
  }

  async waitForBrowserEndpoint(child) {
    return this.waitForChildLine(child, child.stderr, {
      maxBytes: 32768,
      matchLine: (line) => {
        const match = /^DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[A-Za-z0-9_-]+)$/.exec(line);
        return match ? match[1] : null;
      },
      invalidError: 'owned browser readiness invalid',
      startError: 'owned browser failed to start',
      exitError: 'owned browser exited before readiness'
    });
  }

  async startBrowser(profileDirectory) {
    this.checkActive();
    await mkdir(profileDirectory, { mode: 0o700 });
    this.checkActive();
    const args = this.options.browserArgs(profileDirectory);
    const child = this.spawnOwned(this.options.browserBinary, args, {
      cwd: this.options.root,
      env: this.options.childEnvironment?.(this.ownedRoot),
      stdio: ['ignore', 'ignore', 'pipe']
    });
    this.browser = child;
    try {
      this.cdpEndpoint = await this.waitForBrowserEndpoint(child);
      this.checkActive();
    } catch (error) {
      await this.stopBrowser();
      throw error;
    }
  }

  async stopBrowser() {
    const child = this.browser;
    this.browser = null;
    this.cdpEndpoint = null;
    if (child) await this.stopOwnedChild(child);
  }

  async provision(path) {
    this.checkActive();
    const credentialPath = join(this.ownedRoot, 'credential.input');
    await this.options.writeCredential(credentialPath);
    this.checkActive();
    const args = [path, credentialPath, '--origin', `http://${this.options.host}:${this.options.port}`];
    if (this.options.enablePersistence && !this.keyProvisioned) {
      this.dataDir = join(this.ownedRoot, 'data');
      await mkdir(this.dataDir, { mode: 0o700, recursive: true });
      this.keyFile = join(this.ownedRoot, 'master.key');
      args.push('--key-file', this.keyFile);
    }
    try {
      await this.runCommand(this.options.provisionBinary, args, { cwd: this.options.root });
      if (this.options.enablePersistence && !this.keyProvisioned) {
        this.keyProvisioned = true;
      }
    } finally {
      await rm(credentialPath, { force: true });
    }
    this.checkActive();
  }

  async rotate(configPath) {
    const next = join(this.ownedRoot, 'auth.next');
    await rm(next, { force: true });
    this.checkActive();
    await this.provision(next);
    this.checkActive();
    await rename(next, configPath);
    this.checkActive();
  }

  async control(command, configPath) {
    this.checkActive();
    if (command !== 'restart' && command !== 'rotate') throw new Error('invalid control command');
    await this.stopServer();
    this.checkActive();
    if (command === 'rotate') await this.rotate(configPath);
    this.checkActive();
    await this.startServer(configPath);
    this.checkActive();
  }

  async listenServer(server, target, errorMessage) {
    let onError;
    let onAbort;
    let onListening;
    const listening = new Promise((resolve, reject) => {
      onError = () => reject(new Error(errorMessage));
      onAbort = () => {
        if (server.listening) server.close();
        else server.once('listening', () => server.close());
        reject(new LauncherAbortError());
      };
      onListening = () => resolve();
      server.once('error', onError);
      server.once('listening', onListening);
      if (this.signal.aborted) onAbort();
      else {
        this.signal.addEventListener('abort', onAbort, { once: true });
        server.listen(target);
      }
    });
    try {
      await deadline(listening, this.options.startupTimeoutMs, () => this.abort());
      this.checkActive();
    } finally {
      if (onError) server.off('error', onError);
      if (onListening) server.off('listening', onListening);
      if (onAbort) this.signal.removeEventListener('abort', onAbort);
    }
  }

  async closeServer(server) {
    if (!server) return;
    if (server.listening) {
      await deadline(new Promise((resolve) => server.close(resolve)), this.options.stopTimeoutMs);
    } else {
      const closeOnListen = () => server.close();
      server.once('listening', closeOnListen);
      server.once('error', () => server.off('listening', closeOnListen));
    }
  }

  async startControl(configPath) {
    this.checkActive();
    const server = createServer((socket) => {
      if (this.signal.aborted) return socket.destroy();
      this.sockets.add(socket);
      socket.once('close', () => this.sockets.delete(socket));
      socket.setEncoding('utf8');
      socket.setTimeout(this.options.controlTimeoutMs);
      let input = '';
      let handled = false;
      const fail = () => { if (!socket.destroyed) socket.end('error\n'); };
      socket.on('error', () => {});
      socket.on('timeout', fail);
      socket.on('data', (chunk) => {
        if (handled) return;
        input += chunk;
        if (input.length > 32) { handled = true; return fail(); }
        const newline = input.indexOf('\n');
        if (newline === -1) return;
        handled = true;
        const command = input.slice(0, newline).replace(/\r$/, '');
        const operation = this.controlQueue.then(() => this.control(command, configPath));
        this.controlQueue = operation.catch(() => {});
        this.trackTask(operation).then(() => socket.end('ok\n'), fail);
      });
    });
    this.controlServer = server;
    await this.listenServer(server, join(this.ownedRoot, 'control.sock'), 'owned control failed');
  }

  async stopControl() {
    const current = this.controlServer;
    this.controlServer = null;
    for (const socket of this.sockets) socket.destroy();
    this.sockets.clear();
    await this.closeServer(current);
    await this.controlQueue.catch(() => {});
  }

  async startWorkerMonitor() {
    this.checkActive();
    const nonce = randomBytes(16).toString('hex');
    const server = createServer((socket) => {
      if (this.signal.aborted) return socket.destroy();
      this.allWorkerSockets.add(socket);
      socket.once('close', () => {
        this.allWorkerSockets.delete(socket);
        this.workerSockets.delete(socket);
      });
      socket.setEncoding('utf8');
      socket.setTimeout(this.options.startupTimeoutMs);
      let buffer = '';
      let authenticated = false;
      socket.on('error', () => {});
      socket.on('timeout', () => { if (!authenticated) socket.destroy(); });
      socket.on('data', (chunk) => {
        if (authenticated) return;
        if (buffer.length + chunk.length > 64) return socket.destroy();
        buffer += chunk;
        const newline = buffer.indexOf('\n');
        if (newline === -1) return;
        if (buffer.slice(0, newline).replace(/\r$/, '') !== nonce) return socket.destroy();
        authenticated = true;
        socket.setTimeout(0);
        this.workerSockets.add(socket);
      });
    });
    this.workerServer = server;
    await this.listenServer(server, { host: this.options.host, port: 0, exclusive: true }, 'owned worker monitor failed');
    const address = server.address();
    if (!address || typeof address === 'string') throw new Error('owned worker monitor address invalid');
    await writeFile(join(this.ownedRoot, 'worker.endpoint'), `${address.port}\n${nonce}\n`, { mode: 0o600, flag: 'wx' });
    this.checkActive();
  }

  async stopWorkerMonitor() {
    const current = this.workerServer;
    this.workerServer = null;
    if (this.workerSockets.size > 0) {
      const end = Date.now() + this.options.stopTimeoutMs;
      while (this.workerSockets.size > 0 && Date.now() < end) {
        await new Promise((resolve) => setTimeout(resolve, 10));
      }
    }
    const leakedWorkers = this.workerSockets.size;
    for (const socket of this.allWorkerSockets) socket.destroy();
    this.allWorkerSockets.clear();
    this.workerSockets.clear();
    await this.closeServer(current);
    if (leakedWorkers > 0) throw new Error('owned worker cleanup timed out');
  }

  async verifyMissingConfig() {
    // A missing auth config must stop the server with a non-zero exit before it
    // listens, instead of serving 503s behind a healthy-looking /health.
    await this.requirePortFree();
    try {
      await this.runCommand(this.options.serverBinary, ['--auth-config', join(this.ownedRoot, 'missing-auth.bin')], {
        cwd: this.options.root,
        env: this.options.childEnvironment?.(this.ownedRoot)
      });
    } catch (error) {
      if (/^owned command exited [1-9]\d*$/.test(error?.message ?? '')) return;
      throw error;
    }
    throw new Error('missing config did not fail closed');
  }

  async validateOwnedRoot() {
    if (!this.ownedRoot) return null;
    const parent = await realpath(this.options.tempParent ?? tmpdir());
    const actual = await realpath(this.ownedRoot);
    const metadata = await lstat(actual);
    if (actual !== this.ownedRoot || !actual.startsWith(`${parent}${sep}routrix-production-auth-`) || !metadata.isDirectory() || metadata.isSymbolicLink()) {
      throw new Error('owned temporary directory validation failed');
    }
    return actual;
  }

  async stage(label, operation) {
    try {
      return await operation();
    } catch (error) {
      if (!this.options.safeDiagnostics) throw error;
      const status = /^owned command exited (\d+)(?: \((toolchain-unavailable|dependency-unavailable|manifest-unavailable|unclassified)\))?$/.exec(error?.message ?? '');
      const timeout = /^owned test timed out \(phase (connect|unauth|login|csrf|export|import|api|dashboard|complete|unknown)(?:; failure (response-headers-timeout))?\)$/.exec(error?.message ?? '');
      const testExit = /^owned command exited (\d+) \(phase (connect|unauth|login|csrf|export|import|api|dashboard|complete|unknown)(?:; failure (response-headers-timeout))?\)$/.exec(error?.message ?? '');
      const detail = testExit ? `exit ${testExit[1]}; phase ${testExit[2]}${testExit[3] ? `; failure ${testExit[3]}` : ''}` : timeout ? `timeout phase ${timeout[1]}${timeout[2] ? `; failure ${timeout[2]}` : ''}` : status ? `exit ${status[1]}${status[2] ? `; first-line category ${status[2]}` : ''}` : error?.message === 'canonical port unavailable' ? 'port unavailable' : 'failed';
      throw new Error(`${label}: ${detail}`);
    }
  }

  async runMain() {
    await this.stage('port preflight', () => this.requirePortFree());
    await this.stage('temporary root', () => this.createOwnedRoot());
    const configPath = join(this.ownedRoot, 'auth.bin');
    await this.stage('web build', () => this.runCommand(this.options.buildCommand, this.options.buildArgs, { cwd: this.options.web }));
    if (this.options.postBuildCommand) {
      await this.stage('web build', () => this.runCommand(this.options.postBuildCommand, this.options.postBuildArgs ?? [], { cwd: this.options.web }));
    }
    await this.stage('cargo build', () => this.runCommand(this.options.cargoCommand, this.options.cargoArgs, {
      cwd: this.options.root,
      cargoDiagnostic: true,
      stdio: ['ignore', 'ignore', 'pipe']
    }));
    await this.stage('missing config', () => this.verifyMissingConfig());
    await this.stage('provision', () => this.provision(configPath));
    await this.stage('runtime credential', () => this.options.writeCredential(join(this.ownedRoot, 'credential.runtime')));
    this.checkActive();
    await this.stage('test output directory', () => this.options.writeOutputDirectory(join(this.ownedRoot, 'playwright-output')));
    this.checkActive();
    await this.stage('server', () => this.startServer(configPath));
    if (this.options.enableControl !== false) {
      await this.stage('control', () => this.startControl(configPath));
    }
    await this.stage('worker monitor', () => this.startWorkerMonitor());
    if (this.options.browserBinary) {
      await this.stage('browser', () => this.startBrowser(join(this.ownedRoot, 'browser-profile')));
    }
    this.checkActive();
    await this.stage('test', () => this.runCommand(this.options.testCommand, this.options.testArgs, {
      cwd: this.options.web,
      env: this.options.testEnvironment(this.ownedRoot, this.cdpEndpoint),
      testDiagnostic: this.options.safeDiagnostics,
      stdio: this.options.safeDiagnostics ? ['ignore', 'pipe', 'pipe'] : ['ignore', 'inherit', 'inherit']
    }));
    this.checkActive();
  }

  async cleanup() {
    if (this.cleaning) return this.cleaning;
    this.abort();
    this.cleaning = (async () => {
      const errors = [];
      const capture = async (fn) => {
        try { await fn(); } catch (error) { errors.push(error); }
      };
      await capture(() => this.stopControl());
      for (const child of [...this.children]) {
        if (child !== this.server && child !== this.browser) {
          await capture(() => this.stopOwnedChild(child));
        }
      }
      await capture(() => this.stopBrowser());
      await capture(() => this.stopWorkerMonitor());
      await capture(() => this.stopServer());
      for (const child of [...this.children]) {
        await capture(() => this.stopOwnedChild(child));
      }
      await capture(() => deadline(Promise.allSettled([...this.tasks]), this.options.stopTimeoutMs * 2));
      await capture(async () => {
        const directory = await this.validateOwnedRoot();
        if (directory) {
          await rm(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
          try {
            await lstat(directory);
            throw new Error('owned temporary directory still exists');
          } catch (error) {
            if (error?.code !== 'ENOENT') throw error;
          }
        }
      });
      if (this.children.size !== 0) errors.push(new Error('owned children remain'));
      if (errors.length > 0) throw errors[0];
    })();
    return this.cleaning;
  }

  async run(timeoutMs) {
    const main = this.trackTask(this.runMain());
    try {
      await deadline(main, timeoutMs, () => this.abort());
    } finally {
      this.abort();
      await this.cleanup();
      await deadline(main.catch(() => {}), this.options.stopTimeoutMs * 2);
    }
  }
}

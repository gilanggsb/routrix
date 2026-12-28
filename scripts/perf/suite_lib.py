"""Helpers for scripts/perf/suite.py: dashboard session, workloads, RSS/CPU sampler, stats."""

import asyncio
import json
import random
import re
import string
import subprocess
import threading
import time

import aiohttp
from yarl import URL

FILLER = "Pelanggan mengeluh paket telat, email budi.fiktif@contoh.test, telp 0812-0000-1111. "
NO_PROVIDER_MODEL = "perf-suite-no-such-provider/none"
RELOGIN_SECS = 600


def fake_text(kb, salt=None):
    """About kb KB of fake customer data with a name, address, email and phone number."""
    salt = salt or "".join(random.choices(string.ascii_lowercase, k=8))
    head = f"Halo, saya Rina Kusumawati Fiktif {salt}, tinggal di Jl. Kenanga Fiktif No. 7, Kota Mekarjaya 40999. "
    return head + FILLER * int(kb * 1024 / len(FILLER))


CACHED_TEXT = fake_text(2, "perfsuitecached")

# name: (method, path, body factory or None, success codes)
WORKLOADS = {
    "health": ("GET", "/api/health", None, {200, 204}),
    "gateway": ("POST", "/api/dashboard/chat/completions",
                lambda: {"model": NO_PROVIDER_MODEL, "max_tokens": 1,
                         "messages": [{"role": "user", "content": fake_text(2)}]}, {404}),
    "scan": ("POST", "/api/privacy/scan", lambda: {"text": fake_text(2)}, {200}),
    "scan_cached": ("POST", "/api/privacy/scan", lambda: {"text": CACHED_TEXT}, {200}),
    "reads": ("GET", "/api/usage/request-details?limit=20", None, {200}),
}


class Sampler:
    """Samples RSS (MB) and CPU (%) of a process id or a Docker container every 0.5 s."""

    def __init__(self, pid=None, container=None):
        self.pid, self.container, self.samples, self._stop = pid, container, [], False
        self._cpu = 0.0

    def start(self):
        if not (self.pid or self.container):
            return self
        if self.container:
            threading.Thread(target=self._docker_cpu, daemon=True).start()
        threading.Thread(target=self._loop, daemon=True).start()
        return self

    def stop(self):
        self._stop = True

    def now(self):
        return round(self.samples[-1][1]) if self.samples else None

    def window(self, t0, t1):
        return [s for s in self.samples if t0 <= s[0] <= t1 + 0.5]

    def _loop(self):
        while not self._stop:
            try:
                self.samples.append((time.time(), *self._read()))
            except (IndexError, ValueError, OSError):
                pass
            time.sleep(0.5)

    def _read(self):
        if self.pid:
            out = subprocess.run(["ps", "-o", "rss=,%cpu=", "-p", str(self.pid)],
                                 capture_output=True, text=True).stdout.split()
            return int(out[0]) / 1024, float(out[1])
        out = subprocess.run(["docker", "top", self.container, "-o", "pid,rss"],
                             capture_output=True, text=True).stdout.split()
        value = out[3].lower()
        units = {"k": 1 / 1024, "m": 1, "g": 1024}
        rss = float(value[:-1]) * units[value[-1]] if value[-1] in units else int(value) / 1024
        return rss, self._cpu

    def _docker_cpu(self):
        proc = subprocess.Popen(["docker", "stats", "--format", "{{.CPUPerc}}", self.container],
                                stdout=subprocess.PIPE, text=True)
        for line in proc.stdout:
            if self._stop:
                proc.kill()
                break
            match = re.search(r"([0-9.]+)%", line)
            if match:
                self._cpu = float(match.group(1))


class Client:
    """A logged-in dashboard session that runs workloads and records (code, ms, ok) per request."""

    def __init__(self, base, sampler, origin=None):
        self.base, self.sampler, self.session, self.headers = base.rstrip("/"), sampler, None, {}
        self.origin = (origin or base).rstrip("/")
        self.password, self.logged_in_at, self.relogin_lock = None, 0.0, asyncio.Lock()

    async def __aenter__(self):
        # unsafe=True keeps cookies for IP hosts such as 127.0.0.1.
        self.session = aiohttp.ClientSession(connector=aiohttp.TCPConnector(limit=0),
                                             cookie_jar=aiohttp.CookieJar(unsafe=True),
                                             timeout=aiohttp.ClientTimeout(total=120))
        return self

    async def __aexit__(self, *exc):
        await self.session.close()

    async def login(self, password):
        self.password, self.logged_in_at = password, time.time()
        # Log in on a side session, then swap cookies and headers in one step (no await between),
        # so requests in flight during a re-login never mix a new cookie with an old CSRF token.
        headers = {"content-type": "application/json", "Origin": self.origin, "Sec-Fetch-Site": "same-origin"}
        async with aiohttp.ClientSession(cookie_jar=aiohttp.CookieJar(unsafe=True)) as side:
            async with side.post(self.base + "/api/auth/login", json={"password": password},
                                 headers=headers) as resp:
                if resp.status != 200:
                    raise SystemExit(f"login failed: HTTP {resp.status}")
            async with side.get(self.base + "/api/auth/csrf", headers=headers) as resp:
                headers["x-csrf-token"] = (await resp.json())["csrfToken"]
            url = URL(self.base)
            self.session.cookie_jar.update_cookies(side.cookie_jar.filter_cookies(url), url)
        self.headers = headers

    async def json(self, method, path, body=None):
        await self.fresh_session()
        async with self.session.request(method, self.base + path, json=body, headers=self.headers) as resp:
            text = await resp.text()
            if resp.status != 200:
                raise SystemExit(f"{method} {path}: HTTP {resp.status} {text[:200]}")
            return json.loads(text) if text else None

    async def fresh_session(self):
        # A dashboard session lives 15 minutes by default (no sliding renewal), so log in again
        # every 10 minutes during long runs.
        if self.password is None or time.time() - self.logged_in_at < RELOGIN_SECS:
            return
        async with self.relogin_lock:
            if time.time() - self.logged_in_at >= RELOGIN_SECS:
                await self.login(self.password)

    async def one(self, workload, results):
        await self.fresh_session()
        method, path, body, good = WORKLOADS[workload]
        start = time.perf_counter()
        try:
            async with self.session.request(method, self.base + path, json=body() if body else None,
                                            headers=self.headers) as resp:
                await resp.read()
                code = resp.status
        except (aiohttp.ClientError, asyncio.TimeoutError) as err:
            code = "ERR:" + type(err).__name__
        results.append((code, (time.perf_counter() - start) * 1000, code in good))
        return code

    async def closed(self, name, workload, clients, secs):
        """Closed model: each client sends back to back. 429 makes a client wait 0.2 s."""
        results, t0 = [], time.time()
        end = t0 + secs

        async def worker():
            while time.time() < end:
                if await self.one(workload, results) == 429:
                    await asyncio.sleep(0.2)

        await asyncio.gather(*[worker() for _ in range(clients)])
        return summarize(name, results, t0, time.time(), self.sampler)

    async def opened(self, name, mix, secs):
        """Open model: requests start on schedule ({workload: per second}), whatever the latency."""
        results, t0, tasks = [], time.time(), []
        schedule = sorted((i / rate, w) for w, rate in mix.items() for i in range(int(rate * secs)))
        for at, workload in schedule:
            delay = t0 + at - time.time()
            if delay > 0:
                await asyncio.sleep(delay)
            tasks.append(asyncio.create_task(self.one(workload, results)))
        await asyncio.gather(*tasks)
        return summarize(name, results, t0, time.time(), self.sampler)


def percentile(values, q):
    return round(values[min(len(values) - 1, int(len(values) * q))], 1) if values else None


def summarize(name, results, t0, t1, sampler):
    ok_ms = sorted(ms for _, ms, ok in results if ok)
    codes = {}
    for code, _, _ in results:
        codes[str(code)] = codes.get(str(code), 0) + 1
    errors = sum(1 for code, _, ok in results if not ok and code != 429)
    busy = codes.get("429", 0)
    total = max(len(results), 1)
    row = {"test": name, "secs": round(t1 - t0, 1), "requests": len(results),
           "rps": round(len(results) / max(t1 - t0, 0.001), 1),
           "error_pct": round(100 * errors / total, 2), "busy_429_pct": round(100 * busy / total, 2),
           "codes": codes, "p50": percentile(ok_ms, 0.5), "p90": percentile(ok_ms, 0.9),
           "p95": percentile(ok_ms, 0.95), "p99": percentile(ok_ms, 0.99),
           "max": round(ok_ms[-1], 1) if ok_ms else None}
    window = sampler.window(t0, t1)
    if window:
        rss, cpu = [s[1] for s in window], [s[2] for s in window]
        row.update(rss_avg=round(sum(rss) / len(rss)), rss_peak=round(max(rss)),
                   cpu_avg=round(sum(cpu) / len(cpu)), cpu_peak=round(max(cpu)))
    print(json.dumps(row), flush=True)
    return row

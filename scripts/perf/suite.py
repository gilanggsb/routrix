#!/usr/bin/env python3
"""Runs smoke, load, stress, spike and soak tests against a Routrix server.

Usage:
  pip install aiohttp
  ROUTRIX_PASSWORD=... scripts/perf/suite.py --base http://127.0.0.1:20127 \
      [--pid PID | --container NAME] [--ner] [--tests smoke,load,stress,spike,soak] \
      [--soak-minutes 10] [--quick] [--out results.json]

Prints one JSON line per step (p50/p90/p95/p99 in ms, requests/s, error %, 429 %, and RSS/CPU
when --pid or --container is given) and writes all rows to --out. No request reaches a
provider: gateway steps ask for a model with no provider, so Routrix answers 404 after auth,
body parsing and routing. Scans use /api/privacy/scan with fake data.

The run turns the NER setting on and off as each step needs and puts the old value back at
the end. --ner adds the NER steps; the NER files must be installed (Privacy page). Run it
against a test server, not one that serves real traffic.
"""

import argparse
import asyncio
import json
import os
import sys

from suite_lib import Client, Sampler

STRESS_CLIENTS = (8, 32, 128, 256)
NER_CLIENTS = (1, 2, 4, 8)


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--base", required=True, help="server URL, for example http://127.0.0.1:20127")
    parser.add_argument("--origin", help="dashboard origin when it differs from --base (behind a proxy)")
    parser.add_argument("--pid", type=int, help="server process id, to record RSS and CPU")
    parser.add_argument("--container", help="Docker container name, to record RSS and CPU")
    parser.add_argument("--ner", action="store_true", help="add NER steps (NER files must be installed)")
    parser.add_argument("--tests", default="smoke,load,stress,spike,soak", help="comma separated")
    parser.add_argument("--soak-minutes", type=int, default=10)
    parser.add_argument("--quick", action="store_true", help="short steps, to check the setup")
    parser.add_argument("--out", default="perf-suite.json", help="JSON file for all rows")
    args = parser.parse_args()
    args.password = os.environ.get("ROUTRIX_PASSWORD") or sys.exit("set ROUTRIX_PASSWORD")
    args.tests = set(args.tests.split(","))
    args.step = 5 if args.quick else 1
    if args.quick:
        args.soak_minutes = 1
    return args


class Suite:
    def __init__(self, client, args):
        self.c, self.a, self.out = client, args, {}
        self.firewall = None

    def secs(self, full):
        return max(3, full // self.a.step)

    async def set_ner(self, enabled):
        firewall = json.loads(json.dumps(self.firewall))
        firewall.setdefault("ner", {})["enabled"] = enabled
        await self.c.json("PATCH", "/api/settings", {"privacyFirewall": firewall})

    async def smoke(self):
        await self.set_ner(False)
        rows = {}
        steps = ["health", "gateway", "scan", "reads"] + (["ner_cold", "ner_warm"] if self.a.ner else [])
        for step in steps:
            if step == "ner_cold":
                await self.set_ner(True)
            results = []
            await self.c.one("scan" if step.startswith("ner") else step, results)
            code, ms, ok = results[0]
            rows[step] = {"code": code, "ms": round(ms, 1), "pass": ok}
        print("smoke", json.dumps(rows), flush=True)
        self.out["smoke"] = rows
        if not all(r["pass"] for r in rows.values()):
            sys.exit("smoke failed: fix the setup before the other tests")

    async def load(self):
        rows, secs = [], self.secs(60)
        await self.set_ner(False)
        for workload, rate in (("health", 300), ("gateway", 150), ("scan", 150), ("reads", 20)):
            rows.append(await self.c.opened(f"load {workload} @{rate}/s", {workload: rate}, secs))
        if self.a.ner:
            await self.set_ner(True)
            await self.c.one("scan_cached", [])
            for workload, rate, label in (("scan", 1, "ner new text"), ("scan_cached", 150, "ner cached text")):
                rows.append(await self.c.opened(f"load {label} @{rate}/s", {workload: rate}, secs))
        self.out["load"] = rows

    async def stress(self):
        rows, secs = [], self.secs(20)
        await self.set_ner(False)
        for workload in ("gateway", "scan"):
            for clients in STRESS_CLIENTS:
                rows.append(await self.c.closed(f"stress {workload} x{clients}", workload, clients, secs))
        if self.a.ner:
            await self.set_ner(True)
            for clients in NER_CLIENTS:
                rows.append(await self.c.closed(f"stress ner new text x{clients}", "scan", clients, secs))
        self.out["stress"] = rows

    async def spike(self):
        await self.set_ner(False)
        calm = self.secs(20)
        self.out["spike"] = [
            await self.c.opened("spike calm before @20/s", {"gateway": 20}, calm),
            await self.c.closed("spike burst x256", "gateway", 256, self.secs(15)),
            await self.c.opened("spike calm after @20/s", {"gateway": 20}, calm),
        ]

    async def soak(self):
        mix = {"gateway": 50, "reads": 2}
        if self.a.ner:
            await self.set_ner(True)
            await self.c.one("scan_cached", [])
            mix.update(scan_cached=10, scan=0.5)
        else:
            await self.set_ner(False)
            mix["scan"] = 20
        rows = [await self.c.opened(f"soak minute {m + 1}", mix, 60) for m in range(self.a.soak_minutes)]
        await asyncio.sleep(90)
        self.out.update(soak_mix=mix, soak=rows, rss_after_idle_90s=self.c.sampler.now())
        print("rss after 90 s idle:", self.out["rss_after_idle_90s"], flush=True)

    async def run(self):
        await self.c.login(self.a.password)
        # A fresh server has no saved policy yet; the server default is log_only with NER off.
        settings = await self.c.json("GET", "/api/settings")
        self.firewall = settings.get("privacyFirewall") or {"mode": "log_only", "ner": {"enabled": False}}
        self.out["rss_start"] = self.c.sampler.now()
        try:
            for test in ("smoke", "load", "stress", "spike", "soak"):
                if test in self.a.tests:
                    await getattr(self, test)()
        finally:
            await self.c.json("PATCH", "/api/settings", {"privacyFirewall": self.firewall})
        return self.out


async def main():
    args = parse_args()
    sampler = Sampler(args.pid, args.container).start()
    try:
        async with Client(args.base, sampler, args.origin) as client:
            out = await Suite(client, args).run()
    finally:
        sampler.stop()
    with open(args.out, "w") as handle:
        json.dump(out, handle, indent=1)
    print("wrote", args.out)


if __name__ == "__main__":
    asyncio.run(main())

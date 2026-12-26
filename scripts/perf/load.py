#!/usr/bin/env python3
"""Sends waves of parallel chat requests to a Routrix server and prints one JSON line per wave.

Usage:
  ROUTRIX_API_KEY=... scripts/perf/load.py --base http://127.0.0.1:20127 --model <model> \
      --waves 5,10,20 [--pii] [--size-kb 2] [--timeout 240]

Run scripts/perf/rss-sample.sh in another terminal to record memory. --pii adds a fake name and
address to each prompt so the privacy firewall and NER have something to scan.
"""

import argparse
import json
import os
import sys
import threading
import time
import urllib.error
import urllib.request

FILLER = "The customer says the parcel is late and asks for a refund. "
FAKE_PII = (
    "Hi, I am Rina Kusumawati Fiktif, customer {i}, living at Jl. Kenanga Fiktif No. {i}, "
    "RT 03/RW 02, Kel. Sukamaju Fiktif, Kota Mekarjaya 40999. "
)


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--base", required=True, help="server URL, for example http://127.0.0.1:20127")
    parser.add_argument("--model", required=True, help="model or combo name as clients send it")
    parser.add_argument("--waves", default="5,10,20", help="parallel requests per wave, comma separated")
    parser.add_argument("--pii", action="store_true", help="add a fake name and address to each prompt")
    parser.add_argument("--size-kb", type=float, default=1.0, help="approximate prompt size in KB")
    parser.add_argument("--timeout", type=float, default=240.0, help="seconds per request")
    parser.add_argument("--pause", type=float, default=10.0, help="seconds between waves")
    return parser.parse_args()


def prompt(i, args):
    head = FAKE_PII.format(i=i) if args.pii else ""
    body = FILLER * max(1, int(args.size_kb * 1024 / len(FILLER)))
    return f"{head}{body}Summarize this in one sentence. Request {i}."


def send(i, args, key):
    payload = {
        "model": args.model,
        "stream": False,
        "max_tokens": 64,
        "messages": [{"role": "user", "content": prompt(i, args)}],
    }
    request = urllib.request.Request(
        args.base.rstrip("/") + "/v1/chat/completions",
        data=json.dumps(payload).encode(),
        method="POST",
        headers={"content-type": "application/json", "authorization": f"Bearer {key}"},
    )
    start = time.monotonic()
    try:
        with urllib.request.urlopen(request, timeout=args.timeout) as response:
            status = response.status
    except urllib.error.HTTPError as error:
        status = error.code
    except (urllib.error.URLError, TimeoutError, OSError) as error:
        status = f"error:{type(error).__name__}"
    return status, time.monotonic() - start


def run_wave(size, offset, args, key):
    results = [None] * size

    def worker(slot):
        results[slot] = send(offset + slot, args, key)

    threads = [threading.Thread(target=worker, args=(slot,)) for slot in range(size)]
    started = time.monotonic()
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    codes = {}
    for status, _ in results:
        codes[str(status)] = codes.get(str(status), 0) + 1
    latencies = [latency for _, latency in results]
    return {
        "wave": size,
        "codes": codes,
        "avg_s": round(sum(latencies) / size, 2),
        "max_s": round(max(latencies), 2),
        "wall_s": round(time.monotonic() - started, 2),
    }


def main():
    args = parse_args()
    key = os.environ.get("ROUTRIX_API_KEY")
    if not key:
        print("load.py: set ROUTRIX_API_KEY to a Routrix API key", file=sys.stderr)
        return 2
    try:
        waves = [int(part) for part in args.waves.split(",") if part.strip()]
    except ValueError:
        print("load.py: --waves takes numbers, for example 5,10,20", file=sys.stderr)
        return 2
    offset = 0
    for index, size in enumerate(waves):
        if index:
            time.sleep(args.pause)
        print(json.dumps(run_wave(size, offset, args, key)), flush=True)
        offset += size
    return 0


if __name__ == "__main__":
    sys.exit(main())

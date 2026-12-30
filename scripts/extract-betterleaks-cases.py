#!/usr/bin/env python3
"""Statically extract Betterleaks rule test cases into plain JSON.

Usage: python3 -I scripts/extract-betterleaks-cases.py <betterleaks-repo> <commit> <out.json>

Reads <repo>/rules/*.go (never runs Go, never executes repo code). Handles the
rulebuilder.Match / NoMatch / MatchComponent / NoMatchComponent calls whose
arguments are string literals, package-level string consts/vars, `+`,
slicing, strings.Repeat and fmt.Sprintf. Anything else is skipped and counted
by reason, never guessed.
"""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from betterleaks_cases.extract import extract  # noqa: E402


def main():
    repo, commit, out = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
    files = sorted(p for p in (repo / "rules").glob("*.go") if not p.name.endswith("_test.go"))
    rules, skipped, kinds = extract(files)
    doc = {
        "commit": commit,
        "calls": dict(sorted(kinds.items())),
        "rules": dict(sorted(rules.items())),
        "skipped": dict(sorted(skipped.items())),
    }
    out.write_text(json.dumps(doc, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    m = sum(len(r["match"]) for r in rules.values())
    nm = sum(len(r["no_match"]) for r in rules.values())
    print(f"rules={len(rules)} match={m} no_match={nm} calls={doc['calls']} skipped={doc['skipped']}")


if __name__ == "__main__":
    main()

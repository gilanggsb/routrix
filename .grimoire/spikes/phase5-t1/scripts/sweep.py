# sweep.py <bench-binary>: every model x label set x language; prints one JSON line per run.
import json, subprocess, sys, os
B = os.path.abspath(sys.argv[1]); root = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); os.chdir(root)
LS = {
 "L1": {"person": "person", "address": "address"},
 "L2": {"name": "person", "location address": "address"},
 "L3": {"person": "person", "address": "address", "street address": "address", "full address": "address"},
 "L4": {"person name": "person", "full address": "address"},
 "L5": {"person": "person", "name": "person", "address": "address", "location address": "address", "street address": "address"},
}
models = sys.argv[2].split(",") if len(sys.argv) > 2 else ["small", "base", "multi"]
for m in models:
    for k, mp in LS.items():
        for lang in ("id", "en"):
            o = f"out/{m}-{lang}-{k}.jsonl"
            with open(o, "w") as f, open(o[:-6] + ".err", "w") as e:
                subprocess.run([B, "eval", f"models/{m}", f"testset-{lang}.jsonl", ",".join(mp), "4"], stdout=f, stderr=e, check=True)
            s = subprocess.run([sys.executable, "-I", "scripts/score.py", f"testset-{lang}.jsonl", o, ",".join(f"{a}={b}" for a, b in mp.items())], capture_output=True, text=True).stdout
            print(json.dumps({"model": m, "lang": lang, "labels": k, "score": json.loads(s)}), flush=True)

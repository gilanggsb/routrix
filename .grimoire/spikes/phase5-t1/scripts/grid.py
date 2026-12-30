# grid.py: rescore all sweep outputs on a threshold grid; report best label set + thresholds per model.
import json, subprocess, sys, os
os.chdir(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, "scripts")
LS = {"L1": "person=person,address=address", "L2": "name=person,location address=address",
      "L3": "person=person,address=address,street address=address,full address=address",
      "L4": "person name=person,full address=address",
      "L5": "person=person,name=person,address=address,location address=address,street address=address"}
GRID = "0.15,0.2,0.25,0.3,0.35,0.4,0.45,0.5,0.6,0.7"
res = {}
for m in ("small", "base", "multi"):
    for k, mp in LS.items():
        for lang in ("id", "en"):
            out = subprocess.run([sys.executable, "-I", "scripts/score.py", f"testset-{lang}.jsonl", f"out/{m}-{lang}-{k}.jsonl", mp],
                                 capture_output=True, text=True, env={**os.environ, "THR": GRID}).stdout
            res[(m, k, lang)] = json.loads(out)
json.dump({"|".join(k): v for k, v in res.items()}, open("out/grid.json", "w"))
thr = GRID.split(",")
for m in ("small", "base", "multi"):
    best = None
    for k in LS:
        # single global threshold
        for t in thr:
            f = [res[(m, k, l)][t][L]["F1"] for l in ("id", "en") for L in ("person", "address")]
            sc = sum(f) / 4
            if not best or sc > best[0]: best = (sc, k, t, t, f)
        # per-label thresholds
    bestpl = None
    for k in LS:
        for tp in thr:
            for ta in thr:
                f = [res[(m, k, l)][tp]["person"]["F1"] for l in ("id", "en")] + [res[(m, k, l)][ta]["address"]["F1"] for l in ("id", "en")]
                sc = sum(f) / 4
                if not bestpl or sc > bestpl[0]: bestpl = (sc, k, tp, ta, f)
    print(m, "global:", best[1], "thr", best[2], "meanF1 %.2f" % best[0], "[P-id P-en A-id A-en]" if False else "", best[4])
    print(m, "per-label:", bestpl[1], "person thr", bestpl[2], "address thr", bestpl[3], "meanF1 %.2f" % bestpl[0], bestpl[4])

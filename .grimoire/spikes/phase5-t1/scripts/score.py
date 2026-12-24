# score.py <testset.jsonl> <preds.jsonl> <labelmap: modelLabel=person|address,...>
# Match rule: gold counted found if same-label predicted chars cover >=50% of gold span.
# Pred is TP if it overlaps a same-label gold by >=50% of the gold or >=50% of the pred.
import json, sys, os
gold_rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
preds = [json.loads(l) for l in open(sys.argv[2]) if l.strip()]
lmap = dict(kv.split("=") for kv in sys.argv[3].split(","))
def spans(row):
    out, t = [], row["text"]
    for e in row["entities"]:
        s = t.find(e["text"]); out.append((s, s + len(e["text"]), e["label"]))
    return out
res = {}
for thr in [float(x) for x in os.environ.get("THR", "0.3,0.5,0.7").split(",")]:
    c = {L: [0, 0, 0] for L in ("person", "address")}  # tp_pred, n_pred, gold_found, n_gold
    g = {L: [0, 0] for L in ("person", "address")}
    for row, p in zip(gold_rows, preds):
        gs = spans(row)
        ps = [(x["start"], x["end"], lmap.get(x["label"])) for x in p["pred"] if x["score"] >= thr]
        ps = [x for x in ps if x[2]]
        for (s, e, L) in ps:
            c[L][1] += 1
            ok = any(L == gl and (min(e, ge) - max(s, gs_)) >= 0.5 * min(ge - gs_, e - s) for gs_, ge, gl in gs) if False else \
                 any(L == gl and ((min(e, ge) - max(s, gs_)) >= 0.5 * (ge - gs_) or (min(e, ge) - max(s, gs_)) >= 0.5 * (e - s)) for gs_, ge, gl in gs)
            c[L][0] += ok
        for (gs_, ge, gl) in gs:
            g[gl][1] += 1
            cov = set()
            for (s, e, L) in ps:
                if L == gl: cov |= set(range(max(s, gs_), min(e, ge)))
            g[gl][0] += len(cov) >= 0.5 * (ge - gs_)
    r = {}
    for L in ("person", "address"):
        P = c[L][0] / c[L][1] if c[L][1] else 0.0
        R = g[L][0] / g[L][1] if g[L][1] else 0.0
        F = 2 * P * R / (P + R) if P + R else 0.0
        r[L] = {"P": round(P, 2), "R": round(R, 2), "F1": round(F, 2), "npred": c[L][1], "ngold": g[L][1]}
    res[thr] = r
print(json.dumps(res))

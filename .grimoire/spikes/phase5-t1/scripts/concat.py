# concat.py <testset> <words_per_doc> <out>: join consecutive test lines into longer docs (to test length effects).
import json, sys
rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
n = int(sys.argv[2]); docs, cur = [], {"text": "", "entities": []}
for r in rows:
    cur["text"] = (cur["text"] + " " + r["text"]).strip(); cur["entities"] += r["entities"]
    if len(cur["text"].split()) >= n: docs.append(cur); cur = {"text": "", "entities": []}
if cur["text"]: docs.append(cur)
with open(sys.argv[3], "w") as f:
    for d in docs: f.write(json.dumps(d, ensure_ascii=False) + "\n")

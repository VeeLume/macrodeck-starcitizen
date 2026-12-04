"""Mark icons as confirmed in the review: confirm.py <label>... (drops them from the guessed list)."""
import glob, json, sys
labels = set(sys.argv[1:])
for path in glob.glob("out2/sheet-*.jsonl"):
    rows = [json.loads(l) for l in open(path, encoding="utf-8") if l.strip()]
    hit = False
    for r in rows:
        if r["label"] in labels and "(reviewed)" not in r.get("note", ""):
            r["note"] = (r["note"] + "; " if r.get("note") else "") + "actions confirmed (reviewed)"
            hit = True
    if hit:
        open(path, "w", encoding="utf-8").write("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))

"""Merge the agents' sheet-NN.jsonl into a report and an action -> icons table."""
import collections
import glob
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
index = json.load(open(os.path.join(HERE, "index.json"), encoding="utf-8"))
actions = {}
for line in open(os.path.join(HERE, "actions.tsv"), encoding="utf-8"):
    value, *rest = line.rstrip("\n").split("\t")
    actions[value] = rest

rows, problems = [], []
for path in sorted(glob.glob(os.path.join(HERE, "out1", "sheet-*.jsonl"))):
    for n, line in enumerate(open(path, encoding="utf-8"), 1):
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except json.JSONDecodeError as e:
            problems.append(f"{os.path.basename(path)}:{n} bad json: {e}")
            continue
        if index.get(row.get("label")) != row.get("file"):
            problems.append(f"{row.get('label')}: file {row.get('file')!r} is not {index.get(row.get('label'))!r}")
            row["file"] = index.get(row.get("label"), row.get("file"))
        bad = [a for a in row.get("actions", []) if a not in actions]
        if bad:
            problems.append(f"{row['label']}: unknown actions {bad}")
            row["actions"] = [a for a in row["actions"] if a in actions]
        rows.append(row)

missing = sorted(set(index) - {r["label"] for r in rows}, key=lambda l: tuple(map(int, l.split("."))))
by_action = collections.defaultdict(list)
for r in rows:
    for rank, a in enumerate(r.get("actions", [])):
        by_action[a].append((rank, {"high": 0, "medium": 1, "low": 2}.get(r.get("confidence"), 3), r))

table = {}
for a, hits in by_action.items():
    hits.sort(key=lambda h: (h[0], h[1], h[2]["state"] == "on", h[2]["kind"] != "icon"))
    plain = [h[2] for h in hits if h[2].get("state") != "on"]
    on = [h[2] for h in hits if h[2].get("state") == "on"]
    table[a] = {
        "icons": [r["file"] for r in plain],
        "on": [r["file"] for r in on],
    }

json.dump(rows, open(os.path.join(HERE, "classified.json"), "w", encoding="utf-8"), indent=1)
json.dump(table, open(os.path.join(HERE, "table.json"), "w", encoding="utf-8"), indent=1, sort_keys=True)
kinds = collections.Counter(r.get("kind") for r in rows)
conf = collections.Counter(r.get("confidence") for r in rows if r.get("actions"))
print(f"{len(rows)} icons of {len(index)}; missing {missing[:20]}{'...' if len(missing) > 20 else ''}")
print("kinds", dict(kinds), "matched", sum(bool(r.get('actions')) for r in rows), "confidence", dict(conf))
print(f"{len(table)} actions have an icon, {sum(bool(t['on']) for t in table.values())} an on icon, of {len(actions)}")
print(len(problems), "problems")
for p in problems[:40]:
    print(" ", p)

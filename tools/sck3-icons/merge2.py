"""Merge the second pass (out2/sheet-NN.jsonl): checks, styled.json, table2.json and a review page.

usage: merge2.py <review.html>
"""
import base64
import collections
import glob
import html
import io
import json
import os
import re
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
from sck3 import src  # the pack's pictures, from SCK3_ICONS
AREAS = ["camera", "view", "flight", "power", "weapons", "missiles", "defense", "targeting", "scanning",
         "mining", "salvage", "turret", "seat", "mfd", "cockpit", "onfoot", "emote", "social", "mobiglas",
         "voip", "settings", "ui", "nav", "misc", "decor"]
CONTENT = {"text", "boxed", "glyph-text", "glyph", "tile-part", "decor"}
LOOK = {"plain", "highlight", "on"}
FRAME = {"none", "full", "open-left", "open-right", "open-top", "open-bottom", "sides", "other"}
ORNAMENT = {"none", "brackets", "brackets-wide", "brackets-in", "crosshair", "diagonals", "cross"}
SIDES = {"up", "down", "left", "right", "in", "out", "plus", "minus", "next", "prev", "on", "off", "open",
         "close", "lock", "unlock", "deploy", "retract", "max", "min", "yes", "no"}
NAME = re.compile(r"^([a-z]+)\.([a-z0-9]+(?:-[a-z0-9]+)*)(?:\.([a-z0-9]+))?$")

index = json.load(open(os.path.join(HERE, "index.json"), encoding="utf-8"))
first = {r["label"]: r for r in json.load(open(os.path.join(HERE, "classified.json"), encoding="utf-8"))}
features = json.load(open(os.path.join(HERE, "features.json"), encoding="utf-8"))
actions = {}
for line in open(os.path.join(HERE, "actions.tsv"), encoding="utf-8"):
    value, label, category = line.rstrip("\n").split("\t")
    actions[value] = (label, category)


def order(label):
    return tuple(map(int, label.split(".")))


rows, problems = {}, []
for path in sorted(glob.glob(os.path.join(HERE, "out2", "sheet-*.jsonl"))):
    for n, line in enumerate(open(path, encoding="utf-8"), 1):
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except json.JSONDecodeError as e:
            problems.append(f"{os.path.basename(path)}:{n} bad json: {e}")
            continue
        label = row.get("label")
        if label not in index:
            problems.append(f"{os.path.basename(path)}:{n} unknown label {label!r}")
            continue
        row["file"] = index[label]
        # An `actions` list in the second pass overrides the first pass.
        if "actions" not in row:
            row["actions"] = first.get(label, {}).get("actions", [])
        rows[label] = row

missing = sorted(set(index) - set(rows), key=order)
if missing:
    problems.append(f"missing labels: {missing}")

for label, r in sorted(rows.items(), key=lambda kv: order(kv[0])):
    p = lambda msg: problems.append(f"{label} {r.get('name')}: {msg}")
    m = NAME.match(r.get("name") or "")
    if not m or len(r["name"]) > 48:
        p("bad name")
    elif m.group(1) not in AREAS:
        p(f"unknown area {m.group(1)}")
    for field, allowed in (("content", CONTENT), ("look", LOOK), ("frame", FRAME), ("ornament", ORNAMENT)):
        if r.get(field) not in allowed:
            p(f"{field} {r.get(field)!r}")
    if r.get("content") in ("text", "boxed") and not r.get("render"):
        p("text without render")
    if r.get("content") == "boxed" and "[" not in (r.get("render") or ""):
        p("boxed without [ ] in render")
    pair = r.get("pair")
    if pair:
        other = rows.get(pair.get("label"))
        if pair.get("as") not in SIDES:
            p(f"pair side {pair.get('as')!r}")
        if not other:
            p(f"pair {pair.get('label')} unknown")
        elif (other.get("pair") or {}).get("label") != label:
            p(f"pair {pair['label']} does not point back")
    if r.get("base") and r["base"] not in rows:
        p(f"base {r['base']} unknown")
    f = features[label]
    if (f["grey_fill"] > 0.3) != (r.get("look") == "on"):
        p(f"look {r.get('look')} but grey_fill {f['grey_fill']}")
    if f["frame"] == "standard" and r.get("frame") != "full":
        p(f"measured a standard frame, classified {r.get('frame')}")
    if f["frame"] == "none" and r.get("frame") not in ("none",):
        p(f"measured no frame, classified {r.get('frame')}")
    want = r.get("content") in ("glyph", "glyph-text") and (r.get("look") != "on" or not r.get("base"))
    if r.get("content") == "tile-part" and "kept as pictures" in r.get("note", ""):
        want = "duplicate of" not in r.get("note", "")
    if bool(r.get("bundle")) != want:
        p(f"bundle {r.get('bundle')} but the rule says {want}")

# Names: one per drawing, duplicates folded.
by_name = collections.defaultdict(list)
for label, r in rows.items():
    by_name[r["name"]].append(label)
dupes = {}
for name, labels in by_name.items():
    if len(labels) > 1:
        labels.sort(key=order)
        marked = all("duplicate" in rows[l].get("note", "") for l in labels[1:]) or \
            any("duplicate" in rows[l].get("note", "") for l in labels)
        if marked:
            for l in labels[1:]:
                dupes[l] = labels[0]
        else:
            problems.append(f"name {name} used by {labels} without a duplicate note")

# The table the plugin reads: per action the bundled icons, the on icon, the text to render.
table = {}
for value in actions:
    hits = [r for r in rows.values() if value in r["actions"] and r["label"] not in dupes]
    # `demote` pushes an icon behind the others for its actions.
    rank = lambda r: (0 if r.get("demote") else r["actions"].index(value)) + r.get("demote", 0) * 100
    hits.sort(key=lambda r: (rank(r), order(r["label"])))
    # The on state: the grey-filled look, or the "on" side of an on/off pair.
    # `on_state_for`: the actions (toggles) on which this picture shows the on state.
    is_on = lambda r: (r.get("look") == "on" or (r.get("pair") or {}).get("as") == "on"
                       or value in r.get("on_state_for", []))
    icons = [r["name"] for r in hits if r.get("bundle") and not is_on(r)]
    on = [r["name"] for r in hits if r.get("bundle") and is_on(r)]
    texts = [r["render"] for r in hits if r.get("content") in ("text", "boxed") and r.get("render")]
    if icons or on or texts:
        # What the button shows by default: the best-ranked hit, a picture or the text.
        # A picture wins a tie with a text; the text only leads when it ranks better (a
        # demoted general picture behind numbered texts).
        best_icon = min((rank(r) for r in hits if r.get("bundle") and not is_on(r)), default=None)
        best_text = min((rank(r) for r in hits if r.get("content") in ("text", "boxed") and r.get("render")), default=None)
        default = "text" if best_text is not None and (best_icon is None or best_text < best_icon) else "icon"
        table[value] = {"icons": icons, "on": on, "text": texts[0] if texts else None,
                        "default": default if icons and texts else ("icon" if icons else "text")}

out = [dict(rows[l], duplicate_of=dupes.get(l)) for l in sorted(rows, key=order)]
json.dump(out, open(os.path.join(HERE, "styled.json"), "w", encoding="utf-8"), indent=1)
json.dump(table, open(os.path.join(HERE, "table2.json"), "w", encoding="utf-8"), indent=1, sort_keys=True)


# What the plugin reads (sc-core embeds it): the decor the plugin draws per bundled icon, and per
# action its icons, on icons and the text with its decor. A frame the plugin cannot draw ("other")
# stays in the picture, so the plugin draws none.
def decor(r):
    frame = r.get("frame") if r.get("frame") in DRAWN_FRAMES else "none"
    return {"frame": frame, "ornament": r.get("ornament") or "none", "look": r.get("look") or "plain"}


DRAWN_FRAMES = {"full", "open-left", "open-right", "open-top", "open-bottom", "sides"}
faces_icons = {r["name"]: decor(r) for r in out if r.get("bundle") and not r["duplicate_of"]}
faces_actions = {}
for value, t in table.items():
    text_row = next((r for r in rows.values() if value in r["actions"] and r["label"] not in dupes
                     and r.get("content") in ("text", "boxed") and r.get("render") == t["text"]), None)
    faces_actions[value] = {
        "icons": t["icons"], "on": t["on"], "default": t["default"],
        "text": dict(decor(text_row), text=t["text"]) if t["text"] else None,
    }
missing = {n for f in faces_actions.values() for n in f["icons"] + f["on"]} - set(faces_icons)
assert not missing, f"table names icons that are not bundled: {sorted(missing)}"
json.dump({"icons": faces_icons, "actions": faces_actions},
          open(os.path.join(HERE, "..", "..", "crates", "sc-core", "assets", "sck3-faces.json"), "w",
               encoding="utf-8"), indent=0, sort_keys=True, ensure_ascii=False)

bundled = [r for r in out if r.get("bundle") and not r["duplicate_of"]]
print(f"{len(rows)} of {len(index)} icons; bundled {len(bundled)}, duplicates {len(dupes)}")
for field in ("content", "look", "frame", "ornament"):
    print(f"  {field}:", dict(collections.Counter(r.get(field) for r in out)))
print("  areas (bundled):", dict(collections.Counter(r["name"].split(".")[0] for r in bundled)))
print(f"  pairs: {sum(1 for r in out if r.get('pair'))}")
print(f"{len(table)} actions: {sum(bool(t['icons']) for t in table.values())} with an icon, "
      f"{sum(bool(t['text']) and not t['icons'] for t in table.values())} with only a text, of {len(actions)}")
print(len(problems), "problems")
for p in problems:
    print(" ", p)

# Review page, grouped by area.
thumbs = {}


def thumb(f):
    if f not in thumbs:
        im = Image.open(src(f)).convert("RGBA").resize((72, 72), Image.LANCZOS)
        buf = io.BytesIO()
        im.save(buf, "PNG", optimize=True)
        thumbs[f] = base64.b64encode(buf.getvalue()).decode()
    return f"<img src='data:image/png;base64,{thumbs[f]}'>"


def card(r):
    tags = [r.get("content"), r.get("look") if r.get("look") != "plain" else None,
            f"frame {r['frame']}" if r.get("frame") not in ("none", None) else None,
            r.get("ornament") if r.get("ornament") not in ("none", None) else None]
    pair = r.get("pair")
    extra = []
    if pair:
        extra.append(f"pair {pair['as']} ↔ {rows[pair['label']]['name'] if pair['label'] in rows else pair['label']}")
    if r.get("render"):
        extra.append("draws: " + html.escape(r["render"].replace("\n", " ⏎ ")))
    if r["duplicate_of"]:
        extra.append(f"duplicate of {r['duplicate_of']}")
    if r.get("note"):
        extra.append(html.escape(r["note"]))
    cls = "keep" if r.get("bundle") and not r["duplicate_of"] else "drop"
    tip = html.escape(f"{r['label']} {r['file']}")
    return (f"<figure class='{cls}' title='{tip}'>{thumb(r['file'])}<figcaption><b>{html.escape(r['name'])}</b>"
            f"<span class='old'>{r['label']} · {html.escape(r['file'])}</span>"
            f"<span class='tags'>{' · '.join(t for t in tags if t)}</span>"
            + "".join(f"<span class='x'>{e}</span>" for e in extra) + "</figcaption></figure>")


groups = collections.defaultdict(list)
for r in out:
    groups[r["name"].split(".")[0] if NAME.match(r["name"] or "") else "?"].append(r)
for g in groups.values():
    g.sort(key=lambda r: r["name"])
sections = []
for area in AREAS + ["?"]:
    if area not in groups:
        continue
    g = groups[area]
    keep = sum(1 for r in g if r.get("bundle") and not r["duplicate_of"])
    sections.append(f"<h2 id='{area}'>{area} <small>{keep} bundled of {len(g)}</small></h2>"
                    f"<div class='grid'>{''.join(card(r) for r in g)}</div>")
nav = " ".join(f"<a href='#{a}'>{a}</a>" for a in AREAS + ["?"] if a in groups)
page = f"""<!doctype html><meta charset=utf-8><title>SCK3 icons: styles and names</title>
<style>
body{{background:#15161a;color:#ddd;font:13px system-ui,sans-serif;margin:24px}}
nav{{position:sticky;top:0;background:#15161a;padding:8px 0;z-index:1}} nav a{{color:#8bf;margin-right:10px}}
h2 small{{color:#888;font-weight:normal}}
.grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(250px,1fr));gap:8px}}
figure{{margin:0;display:flex;gap:8px;padding:6px;border-radius:6px;background:#1e2026}}
figure.drop{{opacity:.45}} figure img{{width:72px;height:72px;background:#000;border-radius:6px;flex:none}}
figcaption{{display:flex;flex-direction:column;gap:2px;min-width:0}}
figcaption b{{color:#fff;word-break:break-all}} .old{{color:#777;font-size:11px;word-break:break-all}}
.tags{{color:#e9b65c}} .x{{color:#aaa;font-size:11px}}
label{{color:#aaa}}
</style>
<h1>SCK3 icons: styles and new names</h1>
<p>{len(out)} icons, {len(bundled)} bundled (bright), the rest dimmed: text and boxed text the plugin draws,
on looks the plugin draws as a grey fill, duplicates, decor and tile parts. Hover a card for the old file.</p>
<label><input type=checkbox onchange="document.body.classList.toggle('hide',this.checked)"> only bundled</label>
<style>.hide figure.drop{{display:none}}</style>
<nav>{nav}</nav>
{''.join(sections)}
"""
if len(sys.argv) > 1:
    open(sys.argv[1], "w", encoding="utf-8").write(page)
    print("wrote", sys.argv[1])

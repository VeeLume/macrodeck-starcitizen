"""One page: what the plugin draws next to the SCK3 original, and the icons that need an eye.

usage: review3.py <out.html>
"""
import base64
import collections
import html
import io
import json
import os
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
rows = {r["label"]: r for r in json.load(open(os.path.join(HERE, "styled.json"), encoding="utf-8"))}
first = {r["label"]: r for r in json.load(open(os.path.join(HERE, "classified.json"), encoding="utf-8"))}
uncertain = json.load(open(os.path.join(HERE, "uncertain.json"), encoding="utf-8"))
actions = {}
for line in open(os.path.join(HERE, "actions.tsv"), encoding="utf-8"):
    value, label, _ = line.rstrip("\n").split("\t")
    actions[value] = label


def b64(im, size):
    im = im.convert("RGBA")
    if im.size != (size, size):
        im = im.resize((size, size), Image.LANCZOS)
    bg = Image.new("RGBA", im.size, (0, 0, 0, 255))
    bg.alpha_composite(im)
    buf = io.BytesIO()
    bg.convert("RGB").save(buf, "PNG", optimize=True)
    return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()


def original(label, size):
    return b64(Image.open(os.path.join(SRC, rows[label]["file"])).crop((0, 0, 288, 288)), size)


def rendered(label, size):
    for rid in (label, "img-" + label):
        path = os.path.join(HERE, "rendered", rid + ".png")
        if os.path.exists(path):
            return b64(Image.open(path), size)
    return None


def tags(r):
    t = [r["content"]]
    if r["look"] != "plain":
        t.append(r["look"])
    if r["frame"] not in ("none", "full"):
        t.append("frame " + r["frame"])
    if r.get("ornament", "none") != "none":
        t.append(r["ornament"])
    return " · ".join(t)


def pair(label, caption=None, size=120):
    r = rows[label]
    cap = caption or tags(r)
    return (f"<figure class=pair><div><img src='{original(label, size)}' title='SCK3 original'>"
            f"<img src='{rendered(label, size)}' title='drawn by the plugin'></div>"
            f"<figcaption><b>{html.escape(r['name'])}</b><span>{label} · {html.escape(cap)}</span></figcaption></figure>")


def card(label):
    r = rows[label]
    acts = r.get("actions") or []
    act = "<br>".join(html.escape(actions.get(a, a)) + f" <code>{html.escape(a)}</code>" for a in acts[:3]) or "<i>no action</i>"
    keep = "bundled" if r["bundle"] and not r.get("duplicate_of") else "drawn / left out"
    return (f"<figure class=card><img src='{original(label, 84)}'><figcaption><b>{html.escape(r['name'])}</b>"
            f"<span>{label} · {html.escape(tags(r))} · {keep}</span><span class=act>{act}</span></figcaption></figure>")


features = [
    ("Plain text", ["1.11", "19.27", "4.3", "1.2"]),
    ("Boxed words", ["3.26", "4.4", "18.31", "10.23"]),
    ("Brackets", ["20.17", "20.18", "2.6", "14.36", "14.33"]),
    ("Crosshair and cross", ["20.13", "2.32", "20.29"]),
    ("Diagonal corner lines", ["20.30", "21.24"]),
    ("Highlight glow", ["1.5", "6.25", "1.20", "6.30"]),
    ("On fill", ["20.33", "3.27", "20.22", "4.5"]),
    ("Frame open on one side", ["10.25", "1.3"]),
]
features = [(t, [l for l in ls if l in rows and rendered(l, 8)]) for t, ls in features]
bundled = [l[4:] for l in sorted(os.listdir(os.path.join(HERE, "rendered"))) if l.startswith("img-")]
bundled = [l.removesuffix(".png") for l in bundled]

drawn = collections.defaultdict(list)
for label, r in rows.items():
    if r["content"] in ("text", "boxed") and not r.get("duplicate_of") and rendered(label, 8):
        key = r.get("ornament", "none") if r.get("ornament", "none") != "none" else (
            r["look"] if r["look"] != "plain" else r["content"])
        drawn[key].append(label)

order = lambda l: tuple(map(int, l.split(".")))
low = sorted((l for l, r in rows.items() if first.get(l, {}).get("confidence") == "low" and r.get("actions")
              and not r.get("duplicate_of") and "(reviewed)" not in r.get("note", "")), key=order)

parts = ["<h1>SCK3 icons: drawn by the plugin, and what needs your eye</h1>",
         "<nav><a href='#drawn'>Drawn vs original</a> <a href='#eye'>Needs your eye</a> <a href='#low'>Guessed actions</a></nav>",
         "<h2 id=drawn>Drawn by the plugin vs the pack</h2>",
         "<p class=lead>Left the SCK3 original, right what the plugin draws from the data: text, boxes, frame, ornament "
         "and look. Known differences: lines in two sizes (the big digit of VIEW 1–9, the small lines of HOLD ADVANCED "
         "CAMERA CONTROLS), and the pack's tighter boxes on GEAR and ZERO.</p>"]
for title, labels in features:
    parts.append(f"<h3>{title}</h3><div class=grid>{''.join(pair(l) for l in labels)}</div>")
parts.append("<h3>Bundled icons: frame taken out of the picture, drawn back by the plugin</h3>"
             f"<div class=grid>{''.join(pair(l) for l in bundled)}</div>")
parts.append("<details><summary>Every face the plugin draws "
             f"({sum(len(v) for v in drawn.values())})</summary>")
for key in sorted(drawn, key=lambda k: -len(drawn[k])):
    ls = sorted(drawn[key], key=order)
    parts.append(f"<h3>{key} ({len(ls)})</h3><div class=grid>{''.join(pair(l, size=96) for l in ls)}</div>")
parts.append("</details>")

parts.append("<h2 id=eye>Needs your eye</h2><p class=lead>Only what the classification was unsure about, grouped "
             "by the question. Everything else follows the scheme.</p>")
for group, items in uncertain.items():
    parts.append(f"<h3>{html.escape(group)}</h3>")
    for labels, why in items.items():
        ls = [l for l in labels.split() if l in rows]
        parts.append(f"<div class=q><p>{html.escape(why)}</p><div class=grid>{''.join(card(l) for l in ls)}</div></div>")
parts.append(f"<h2 id=low>Guessed actions ({len(low)})</h2><p class=lead>The first pass matched these icons to a game "
             "action with low confidence. A wrong match puts the icon on the wrong button.</p>"
             f"<div class=grid>{''.join(card(l) for l in low)}</div>")

page = f"""<!doctype html><meta charset=utf-8><title>SCK3 icons: drawn vs original</title>
<style>
body{{background:#15161a;color:#ddd;font:13px system-ui,sans-serif;margin:24px;max-width:1500px}}
nav{{position:sticky;top:0;background:#15161a;padding:8px 0;z-index:1}} nav a{{color:#8bf;margin-right:14px}}
h2{{margin-top:40px;border-bottom:1px solid #333;padding-bottom:6px}} h3{{color:#e9b65c;margin:22px 0 8px}}
.lead{{color:#aaa;max-width:900px}}
.grid{{display:flex;flex-wrap:wrap;gap:10px}}
figure{{margin:0;background:#1e2026;border-radius:8px;padding:8px}}
.pair div{{display:flex;gap:4px}} .pair img{{border-radius:6px;display:block}}
figcaption{{display:flex;flex-direction:column;gap:2px;margin-top:6px;max-width:250px}}
figcaption b{{color:#fff;word-break:break-all}} figcaption span{{color:#888;font-size:11px}}
.card{{display:flex;gap:8px;width:330px}} .card img{{width:84px;height:84px;border-radius:6px;flex:none}}
.card figcaption{{margin:0}} .act{{color:#bbb!important}} code{{color:#777;font-size:10px}}
.q{{margin:0 0 14px}} .q p{{margin:4px 0 6px;color:#ccc}}
details summary{{cursor:pointer;color:#8bf;margin:20px 0}}
</style>
{''.join(parts)}
"""
open(sys.argv[1], "w", encoding="utf-8").write(page)
print("wrote", sys.argv[1], len(page) // 1024, "KiB")

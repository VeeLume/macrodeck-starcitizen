"""A self-contained HTML page to review the action -> icon table by eye."""
import base64
import html
import io
import json
import os
import re
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
OUT = sys.argv[1]
rows = json.load(open(os.path.join(HERE, "classified.json"), encoding="utf-8"))
table = json.load(open(os.path.join(HERE, "table.json"), encoding="utf-8"))
by_file = {r["file"]: r for r in rows}
actions = {}
for line in open(os.path.join(HERE, "actions.tsv"), encoding="utf-8"):
    value, label, category = line.rstrip("\n").split("\t")
    actions[value] = (label, category)

thumbs = {}


def thumb(f):
    if f not in thumbs:
        im = Image.open(os.path.join(SRC, f)).convert("RGBA").resize((72, 72), Image.LANCZOS)
        buf = io.BytesIO()
        im.save(buf, "PNG", optimize=True)
        thumbs[f] = base64.b64encode(buf.getvalue()).decode()
    return f"<img src='data:image/png;base64,{thumbs[f]}'>"


def cell(f, on=False):
    r = by_file[f]
    tip = html.escape(f"{r['label']} {f}\n{r.get('shows', '')}\n{r.get('note', '')}")
    cls = f"c-{r.get('confidence', 'low')}{' on' if on else ''}"
    return f"<figure class='{cls}' title='{tip}'>{thumb(f)}<figcaption>{r['label']}</figcaption></figure>"


def action_row(value):
    label, category = actions[value]
    t = table.get(value, {"icons": [], "on": []})
    icons = "".join(cell(f) for f in t["icons"]) or "<span class='none'>no icon</span>"
    on = "".join(cell(f, True) for f in t["on"])
    on = f"<span class='sep'>on:</span>{on}" if on else ""
    return f"<tr><td><b>{html.escape(label)}</b><br><code>{value}</code></td><td>{icons}{on}</td></tr>"


groups = []
src = open(r"..\..\crates\sc-core\assets\toggle-groups.toml", encoding="utf-8").read()
for g in src.split("[[group]]")[1:]:
    m = re.search(r'map = "(.*?)"', g).group(1)
    name = re.search(r'name = "(.*?)"', g).group(1)
    acts = [f"{m}::{a}" for a in re.findall(r'^(?:toggle|on|off) = "(.*?)"', g, re.M)]
    groups.append((name, [a for a in acts if a in actions]))

parts = ["""<!doctype html><meta charset=utf-8><title>SCK3 icons by action</title><style>
body{font:14px system-ui;background:#16161c;color:#ddd;margin:24px}
h2{margin-top:32px;border-bottom:1px solid #333}
table{border-collapse:collapse;width:100%}td{border-bottom:1px solid #2a2a33;padding:6px;vertical-align:top}
td:first-child{width:320px}code{color:#888;font-size:12px}
figure{display:inline-block;margin:2px;text-align:center}figure img{background:#000;border:2px solid #000;border-radius:6px}
figcaption{font-size:11px;color:#999}.c-medium img{border-color:#b7791f}.c-low img{border-color:#c53030}
.on img{box-shadow:0 0 0 2px #3182ce}.sep{color:#3182ce;margin:0 6px}.none{color:#666}
.key span{margin-right:16px}</style>
<h1>SCK3 icons by game action</h1>
<p class=key><span>Border: none = high confidence</span><span style='color:#b7791f'>orange = medium</span>
<span style='color:#c53030'>red = low</span><span style='color:#3182ce'>blue = on look</span>
Hover an icon for its file, what was seen, and notes. The first icon is the one a button would get.</p>"""]
parts.append("<h2>Toggle systems</h2><table>")
for name, acts in groups:
    parts.append(f"<tr><td colspan=2 style='color:#9ae6b4'>{html.escape(name)}</td></tr>")
    parts += [action_row(a) for a in acts]
parts.append("</table>")
category_of = {}
for value, (label, category) in actions.items():
    if value in table:
        category_of.setdefault(category, []).append(value)
for category, values in category_of.items():
    parts.append(f"<h2>{html.escape(category)}</h2><table>")
    parts += [action_row(v) for v in values]
    parts.append("</table>")
unmatched = [r for r in rows if not r.get("actions")]
parts.append(f"<h2>Icons with no action ({len(unmatched)})</h2><div>")
parts += [cell(r["file"]) for r in unmatched]
parts.append("</div>")
open(OUT, "w", encoding="utf-8").write("\n".join(parts))
print(OUT, len(thumbs), "thumbnails")

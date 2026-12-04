"""Add `ornament` to every row in out2/*.jsonl: manual tags plus diagonal corner lines found by pixels.
Icons whose only drawing is the ornament become text the plugin draws."""
import glob, json, os
from PIL import Image
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
manual = {
    "brackets": ["20.17", "20.23", "20.24", "20.25", "20.26"],
    "brackets-wide": [f"2.{i}" for i in range(1, 10)] + ["14.36"],
    "brackets-in": ["20.18", "20.31", "14.33"],
    "crosshair": ["20.13", "20.14", "20.15", "20.21", "2.32"],
    "cross": ["20.29"],
}
to_text = set(sum(manual.values(), [])) | {"15.34", "16.8", "18.2", "20.30", "20.34", "21.24"}
glyph_kept = {"3.7": "ladder ticks on the frame sides are the pictogram"}
tag = {l: o for o, ls in manual.items() for l in ls}

def diagonals(path):
    im = Image.open(path).convert("RGBA")
    white = lambda p: (lambda v: v[3] > 128 and min(v[:3]) > 200)(im.getpixel(p))
    on = [(41, 41), (246, 41), (41, 246), (246, 246), (51, 51), (236, 236)]
    off = [(41, 60), (60, 41), (246, 60), (227, 246)]
    return all(white(p) for p in on) and not any(white(p) for p in off)

changed = []
for path in sorted(glob.glob("out2/sheet-*.jsonl")):
    rows = [json.loads(l) for l in open(path, encoding="utf-8") if l.strip()]
    for r in rows:
        f = json.load(open("index.json"))[r["label"]] if False else None
        file = r.get("file") or json.load(open("index.json"))[r["label"]]
        orn = tag.get(r["label"])
        if orn is None and r["content"] not in ("tile-part", "decor") and diagonals(os.path.join(SRC, file)):
            orn = "diagonals"
        r["ornament"] = orn or "none"
        if r["label"] in to_text and r["content"] in ("glyph-text", "glyph", "text"):
            if r["content"] != "text" or not r.get("render"):
                r["content"] = "text"
                r["glyph"] = None
                r["render"] = r.get("render") or (r.get("text") or "").replace(" ", "\n")
                changed.append((r["label"], r["name"], r["render"]))
            r["bundle"] = False
        if r["label"] in glyph_kept:
            r["content"] = "glyph-text"; r["render"] = None; r["bundle"] = True
            r["note"] = (r.get("note") + "; " if r.get("note") else "") + glyph_kept[r["label"]]
        if r["label"] == "2.32" or (r["ornament"] == "brackets-wide" and r["frame"] == "other"):
            r["frame"] = "none"
    open(path, "w", encoding="utf-8").write("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
for c in changed: print("to text:", c)

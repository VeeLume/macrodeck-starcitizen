"""Build samples.json for the renderer: every icon the plugin draws, and some bundled icons with the frame
taken out (the plugin draws it back)."""
import json, math, os
from PIL import Image
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
rows = json.load(open("styled.json", encoding="utf-8"))
feat = json.load(open("features.json", encoding="utf-8"))
os.makedirs("stripped", exist_ok=True)

def frame_of(r):
    f = r["frame"]
    return f if f in ("none", "full", "open-left", "open-right", "open-top", "open-bottom") else "full"

def strip(label, file):
    """Clear the standard frame: pixels within 3.5 of the frame's centre line."""
    im = Image.open(os.path.join(SRC, file)).convert("RGBA").crop((0, 0, 288, 288))
    px = im.load()
    a, b, r = 7.0, 281.0, 53.0
    c, h = (a + b) / 2, (b - a) / 2
    for y in range(288):
        for x in range(288):
            qx = abs(x + 0.5 - c) - h + r; qy = abs(y + 0.5 - c) - h + r
            d = math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - r
            if abs(d) < 3.6:
                px[x, y] = (255, 255, 255, 0)
    out = os.path.abspath(os.path.join("stripped", label + ".png"))
    im.save(out)
    return out

samples = []
for r in rows:
    if r["duplicate_of"]:
        continue
    decor = {"frame": frame_of(r), "ornament": r.get("ornament", "none"), "look": r["look"]}
    if r["content"] in ("text", "boxed") and r.get("render"):
        samples.append({"id": r["label"], "text": r["render"], **decor})
bundled = [r for r in rows if r["bundle"] and not r["duplicate_of"] and feat[r["label"]]["frame"] == "standard"]
pick = ["18.11", "4.2", "4.6", "1.23", "1.36", "1.35", "8.2", "9.10", "21.22", "15.33", "5.15", "13.12"]
for r in rows:
    if r["label"] in pick:
        # Only the standard frame is taken out and drawn back; the look and any
        # ornament stay in the picture.
        framed = feat[r["label"]]["frame"] == "standard"
        image = strip(r["label"], r["file"]) if framed else os.path.join(SRC, r["file"])
        samples.append({"id": "img-" + r["label"], "image": image,
                        "frame": "full" if framed else "none", "ornament": "none", "look": "plain"})
json.dump(samples, open("samples.json", "w", encoding="utf-8"), indent=1)
print(len(samples), "samples")

"""Measure each icon's frame, fill and ink: features.json (label -> measurements)."""
import json, os, sys, collections
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
W, BAND = 288, 28
index = json.load(open(os.path.join(HERE, "index.json"), encoding="utf-8"))
ref = Image.open(os.path.join(SRC, "flight-movement_gear-icon.png")).convert("RGBA").getchannel("A")
ring_pts = [(x, y) for y in range(W) for x in range(W) if x < BAND or y < BAND or x >= W - BAND or y >= W - BAND]
inner_box = (BAND + 4, BAND + 4, W - BAND - 4, W - BAND - 4)
r0 = [ref.getpixel(p) > 128 for p in ring_pts]

out = {}
for label, f in index.items():
    im = Image.open(os.path.join(SRC, f)).convert("RGBA")
    size = im.size
    im = im.crop((0, 0, W, W))
    a = im.getchannel("A")
    ring = [a.getpixel(p) > 128 for p in ring_pts]
    d = sum(p != q for p, q in zip(r0, ring))
    ring_ink = sum(ring) / len(ring)
    frame = "standard" if d < 400 else ("none" if ring_ink < 0.05 else "other")
    inner = im.crop(inner_box)
    px = list(inner.getdata())
    grey = sum(1 for p in px if p[3] > 200 and 100 <= p[0] <= 160 and p[0] == p[1] == p[2])
    white = sum(1 for p in px if p[3] > 128 and p[0] > 200)
    fill = grey / len(px)
    ink_box = inner.getchannel("A").point(lambda v: 255 if v > 128 else 0).getbbox()
    out[label] = {
        "file": f, "size": list(size), "frame": frame, "frame_diff": d,
        "grey_fill": round(fill, 3), "white_ink": round(white / len(px), 3),
        "ink_box": list(ink_box) if ink_box else None,
    }
json.dump(out, open(os.path.join(HERE, "features.json"), "w", encoding="utf-8"), indent=1)
c = collections.Counter((v["frame"], v["grey_fill"] > 0.3) for v in out.values())
print(c)

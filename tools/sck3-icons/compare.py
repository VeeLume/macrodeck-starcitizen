"""Side-by-side sheet: original | rendered, for a list of labels. usage: compare.py out.png label..."""
import json, os, sys
from PIL import Image, ImageDraw
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
idx = json.load(open("index.json"))
def on_black(im):
    bg = Image.new("RGBA", im.size, (0, 0, 0, 255)); bg.alpha_composite(im); return bg.convert("RGB")
labels = sys.argv[2:]
cols = 6; W = 144 * 2 + 12; H = 144 + 16
sheet = Image.new("RGB", (cols * W, ((len(labels) + cols - 1) // cols) * H), (40, 40, 48))
d = ImageDraw.Draw(sheet)
for i, l in enumerate(labels):
    rid = l if os.path.exists(f"rendered/{l}.png") else "img-" + l
    orig = on_black(Image.open(os.path.join(SRC, idx[l])).convert("RGBA").crop((0, 0, 288, 288)).resize((144, 144), Image.LANCZOS))
    rend = on_black(Image.open(f"rendered/{rid}.png").convert("RGBA"))
    x, y = (i % cols) * W, (i // cols) * H
    sheet.paste(orig, (x, y)); sheet.paste(rend, (x + 146, y))
    d.text((x + 2, y + 146), l, fill=(255, 220, 0))
sheet.save(sys.argv[1])

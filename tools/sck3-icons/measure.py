"""Geometry of SCK3 frames and ornaments: connected parts of each icon outside the text area."""
import json, os, sys
from PIL import Image
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
idx = json.load(open("index.json"))
def mask(label):
    im = Image.open(os.path.join(SRC, idx[label])).convert("RGBA").crop((0, 0, 288, 288))
    a = im.getchannel("A").load(); rgb = im.load()
    return [[a[x, y] > 128 for x in range(288)] for y in range(288)], im
def parts(m):
    seen = [[False]*288 for _ in range(288)]; out = []
    for y in range(288):
        for x in range(288):
            if m[y][x] and not seen[y][x]:
                st = [(x, y)]; seen[y][x] = True; xs = []; ys = []
                while st:
                    cx, cy = st.pop(); xs.append(cx); ys.append(cy)
                    for nx, ny in ((cx+1,cy),(cx-1,cy),(cx,cy+1),(cx,cy-1)):
                        if 0 <= nx < 288 and 0 <= ny < 288 and m[ny][nx] and not seen[ny][nx]:
                            seen[ny][nx] = True; st.append((nx, ny))
                out.append((min(xs), min(ys), max(xs), max(ys), len(xs)))
    return out
for label in sys.argv[1:]:
    m, im = mask(label)
    ps = sorted(parts(m), key=lambda p: -p[4])
    print(label, idx[label])
    for p in ps[:14]:
        print("   box", p[:4], "size", p[2]-p[0]+1, "x", p[3]-p[1]+1, "px", p[4])
    row = [im.getpixel((x, 144)) for x in range(0, 24)]
    print("   row144 alpha", [p[3] for p in row])
    print("   col144 alpha top", [im.getpixel((144, y))[3] for y in range(0, 24)])
    print("   centre-left rgba", im.getpixel((40, 144)), "diag", [im.getpixel((d, d))[3] for d in range(0, 60, 3)])

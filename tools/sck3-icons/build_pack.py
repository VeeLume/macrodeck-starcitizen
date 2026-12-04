"""Build the bundled Macro Deck icon pack from the SCK3 icons and the reviewed data.

usage: SCK3_ICONS=<white icons folder> python build_pack.py <out.macroDeckIconPack>

Takes every icon styled.json marks to bundle (run merge2.py first), under its new name. What
the plugin draws itself is taken out of the picture: the frame (full, open on a side, sides),
the glow and the ornaments, as styled.json records them for the icon. The plugin draws them in
its colour and state, so they are never drawn twice. The layer to take out is the plugin's own
(sc-core's render_samples example); frames the plugin cannot draw ("other") stay. Pictures are lossless WebP, the
format Macro Deck keeps as an icon's master. Ids are derived from the names and the archive
carries fixed timestamps, so the same data builds the same bytes.
"""
import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import uuid
import zipfile

from PIL import Image, ImageDraw, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
SIZE = 288
STAMP = "2026-12-03T00:00:00Z"
ZIP_TIME = (2026, 12, 3, 0, 0, 0)
NAMESPACE = uuid.uuid5(uuid.NAMESPACE_URL, "https://github.com/VeeLume/macrodeck-starcitizen/icon-packs/sck3")
PACK = {
    "name": "SCK3 Star Citizen",
    "version": "1.0.0",
    "author": "KVT KORP (Kommander Kornelius Von Tastik), adapted by Veelume",
    "description": (
        "Star Citizen button icons from the StarCitizen Kommand Kontrol Kit (SCK3) by KVT KORP, "
        "MIT licensed, Copyright (c) 2024 KVT KORP / Hyper Ultra. Renamed and reworked for the "
        "Star Citizen plugin: white, without the rounded frame the plugin draws."
    ),
}


DRAWN_FRAMES = {"full", "open-left", "open-right", "open-top", "open-bottom", "sides"}
# Lines the plugin draws are taken out with a margin: the pack's antialiasing differs, and some
# frames sit a pixel off.
LINE_MARGIN = 2
# What is left of a glow after taking the plugin's out is noise, not ink.
GLOW_RESIDUE = 0.12


def decor_of(row):
    """The decor the plugin draws for this icon, or None when it draws nothing."""
    d = {
        "frame": row.get("frame") if row.get("frame") in DRAWN_FRAMES else "none",
        "ornament": row.get("ornament") or "none",
        "look": row.get("look") or "plain",
    }
    return None if d == {"frame": "none", "ornament": "none", "look": "plain"} else d


def decor_key(d):
    return f"{d['frame']}~{d['ornament']}~{d['look']}"


def render_layers(decors, work):
    """Draw each decor, and its lines alone, white on transparent at the pack's size."""
    samples = []
    for d in decors:
        samples.append({"id": decor_key(d), "layer": SIZE, **d})
        samples.append({"id": decor_key(d) + "~lines", "layer": SIZE, **d, "look": "plain"})
    spec = os.path.join(work, "layers.json")
    json.dump(samples, open(spec, "w", encoding="utf-8"))
    root = os.path.normpath(os.path.join(HERE, "..", ".."))
    subprocess.run(["cargo", "run", "-q", "-p", "sc-core", "--example", "render_samples", "--", spec, work],
                   cwd=root, check=True)
    layers = {}
    for d in decors:
        k = decor_key(d)
        full = Image.open(os.path.join(work, k + ".png")).getchannel("A")
        lines = Image.open(os.path.join(work, k + "~lines.png")).getchannel("A")
        grown = dilate(lines)
        layers[k] = (list(full.tobytes()), [a > 0 for a in grown.tobytes()],
                     outside(grown) if d["frame"] == "full" else None)
    return layers


def dilate(alpha):
    """The pixels a line touches, with LINE_MARGIN pixels to spare."""
    return alpha.point(lambda a: 255 if a > 4 else 0).filter(ImageFilter.MaxFilter(2 * LINE_MARGIN + 1))


def outside(grown):
    """The pixels outside a full frame. Ink there is a stray mark of the pack (a neighbouring
    tile's line, a dot in a corner): the plugin's face ends at its frame."""
    im = grown.copy()
    ImageDraw.floodfill(im, (0, 0), 128)
    return [a == 128 for a in im.tobytes()]


def picture(row, layer):
    im = Image.open(os.path.join(SRC, row["file"])).convert("RGBA").crop((0, 0, SIZE, SIZE))
    raw = im.tobytes()
    data = [tuple(raw[i:i + 4]) for i in range(0, len(raw), 4)]
    if layer:
        drawn, lines, out = layer
        for i, (r, g, b, a) in enumerate(data):
            if lines[i] or (out and out[i]):
                data[i] = (0, 0, 0, 0)
            elif drawn[i]:
                # The pack's icons are white over white: take the plugin's layer out of the alpha.
                d = drawn[i] / 255
                left = max(0.0, (a / 255 - d) / (1 - d)) if d < 0.99 else 0.0
                data[i] = (r, g, b, round(left * 255)) if left >= GLOW_RESIDUE else (0, 0, 0, 0)
    # Fully transparent pixels carry no colour: zero them so WebP compresses them away.
    data = [(0, 0, 0, 0) if p[3] == 0 else p for p in data]
    im.putdata(data)
    buf = io.BytesIO()
    im.save(buf, "WEBP", lossless=True, quality=100, method=6, exact=False)
    return buf.getvalue()


def main():
    out = sys.argv[1]
    rows = json.load(open(os.path.join(HERE, "styled.json"), encoding="utf-8"))
    keep = [r for r in rows if r.get("bundle") and not r.get("duplicate_of")]
    names = [r["name"] for r in keep]
    assert len(names) == len({n.lower() for n in names}), "names must be unique"

    decors = {decor_key(d): d for d in map(decor_of, keep) if d}
    with tempfile.TemporaryDirectory() as work:
        layers = render_layers(list(decors.values()), work)

    entries, files, blobs = [], [], []
    for r in sorted(keep, key=lambda r: r["name"]):
        icon_id = str(uuid.uuid5(NAMESPACE, r["name"]))
        d = decor_of(r)
        blob = picture(r, layers[decor_key(d)] if d else None)
        path = f"icons/{icon_id}/master.webp"
        blobs.append((path, blob))
        files.append({"path": path, "sha256": "sha256:" + hashlib.sha256(blob).hexdigest(), "size": len(blob)})
        entries.append({
            "id": icon_id, "name": r["name"], "width": SIZE, "height": SIZE, "isAnimated": False,
            "originalFileName": r["file"], "originalFormat": "png", "state": "Ready",
            "availableSizes": [], "createdAt": STAMP, "updatedAt": STAMP,
        })
    manifest = {
        "id": str(uuid.uuid5(NAMESPACE, "pack")), **PACK,
        "isDefault": False, "isReadOnly": True, "sourceType": "User",
        "createdAt": STAMP, "updatedAt": STAMP, "icons": entries,
        "ai": {"interaction": False, "generatedContent": False, "generatedAssets": False},
        "files": sorted(files, key=lambda f: f["path"]),
    }

    with zipfile.ZipFile(out, "w") as z:
        def put(name, data, compress):
            info = zipfile.ZipInfo(name, ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED if compress else zipfile.ZIP_STORED
            z.writestr(info, data)
        put("pack.json", json.dumps(manifest, indent=1, ensure_ascii=False), True)
        for path, blob in sorted(blobs):
            put(path, blob, False)
    total = sum(len(b) for _, b in blobs)
    print(f"{len(entries)} icons, {total / 1e6:.2f} MB of pictures, {os.path.getsize(out) / 1e6:.2f} MB pack: {out}")


if __name__ == "__main__":
    main()

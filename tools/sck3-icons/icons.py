"""The reviewed icon list, and the table the plugin reads.

usage: python icons.py

Checks `icons.jsonl` and writes `crates/sc-core/assets/sck3-faces.json`: the decor the plugin draws
per bundled icon, and per action its icons, its on icons and its text. Needs nothing but Python.
"""
import collections
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
FACES = os.path.join(HERE, "..", "..", "crates", "sc-core", "assets", "sck3-faces.json")

AREAS = {"camera", "view", "flight", "power", "weapons", "missiles", "defense", "targeting", "scanning",
         "mining", "salvage", "turret", "seat", "mfd", "cockpit", "onfoot", "emote", "social", "mobiglas",
         "voip", "settings", "ui", "nav", "misc", "decor"}
ALLOWED = {
    "content": {"text", "boxed", "glyph-text", "glyph", "tile-part", "decor"},
    "look": {"plain", "highlight", "on"},
    "frame": {"none", "full", "open-left", "open-right", "open-top", "open-bottom", "sides", "other"},
    "ornament": {"none", "brackets", "brackets-wide", "brackets-in", "crosshair", "diagonals", "cross"},
}
# The plugin draws every frame but "other", which stays in the picture.
DRAWN_FRAMES = ALLOWED["frame"] - {"none", "other"}
SIDES = {"up", "down", "left", "right", "in", "out", "plus", "minus", "next", "prev", "on", "off", "open",
         "close", "lock", "unlock", "deploy", "retract", "max", "min", "yes", "no"}
NAME = re.compile(r"^([a-z]+)\.([a-z0-9]+(?:-[a-z0-9]+)*)(?:\.([a-z0-9]+))?$")


def load():
    """Every icon by label, in label order, with `duplicate_of` for a second copy of a drawing."""
    rows = {}
    with open(os.path.join(HERE, "icons.jsonl"), encoding="utf-8") as f:
        for r in map(json.loads, f):
            if r["label"] in rows:
                sys.exit(f"label {r['label']} is used twice")
            rows[r["label"]] = r
    by_name = collections.defaultdict(list)
    for r in rows.values():
        r["duplicate_of"] = by_name[r["name"]][0] if by_name[r["name"]] else None
        by_name[r["name"]].append(r["label"])
    return rows


def bundled(rows):
    """The icons that go into the pack."""
    return [r for r in rows.values() if r["bundle"] and not r["duplicate_of"]]


def decor(row):
    """What the plugin draws around the icon."""
    frame = row["frame"] if row["frame"] in DRAWN_FRAMES else "none"
    return {"frame": frame, "ornament": row["ornament"], "look": row["look"]}


def problems(rows, actions):
    """What breaks the rules of README.md."""
    found = []
    marked = {r["name"] for r in rows.values() if "duplicate" in r["note"]}
    for label, r in rows.items():
        def bad(msg):
            found.append(f"{label} {r['name']}: {msg}")
        m = NAME.match(r["name"])
        if not m or len(r["name"]) > 48:
            bad("bad name")
        elif m.group(1) not in AREAS:
            bad(f"unknown area {m.group(1)}")
        for field, allowed in ALLOWED.items():
            if r[field] not in allowed:
                bad(f"{field} {r[field]!r}")
        if r["content"] in ("text", "boxed") and not r["render"]:
            bad("text without render")
        if r["content"] == "boxed" and "[" not in (r["render"] or ""):
            bad("boxed without [ ] in render")
        if pair := r["pair"]:
            if pair["as"] not in SIDES:
                bad(f"pair side {pair['as']!r}")
            if ((rows.get(pair["label"]) or {}).get("pair") or {}).get("label") != label:
                bad(f"pair {pair['label']} does not point back")
        if unknown := sorted(set(r["actions"]) - set(actions)):
            bad(f"unknown actions {unknown}")
        if r["base"] and r["base"] not in rows:
            bad(f"base {r['base']} unknown")
        if r["duplicate_of"] and r["name"] not in marked:
            bad(f"same name as {r['duplicate_of']} without a duplicate note")
    return found


def actions_table(rows, actions):
    """Per action its bundled icons, on icons and text, best first."""
    table = {}
    for value in actions:
        hits = [r for r in rows.values() if value in r["actions"] and not r["duplicate_of"]]

        # `demote` pushes an icon behind the others for its actions.
        def rank(r):
            return r["demote"] * 100 if r.get("demote") else r["actions"].index(value)

        # The on state: the grey-filled look, the "on" side of a pair, or `on_state_for` this action.
        def is_on(r):
            return (r["look"] == "on" or (r["pair"] or {}).get("as") == "on"
                    or value in r.get("on_state_for", []))

        hits.sort(key=rank)
        icons = [r for r in hits if r["bundle"] and not is_on(r)]
        on = [r for r in hits if r["bundle"] and is_on(r)]
        texts = [r for r in hits if r["content"] in ("text", "boxed")]
        if not (icons or on or texts):
            continue
        # A picture wins a tie with a text; the text only leads when it ranks better.
        text_first = texts and (not icons or rank(texts[0]) < rank(icons[0]))
        # Of several drawings of the same words, the first in label order gives the style.
        style = next((r for r in rows.values() if r in texts and r["render"] == texts[0]["render"]), None)
        table[value] = {
            "icons": [r["name"] for r in icons], "on": [r["name"] for r in on],
            "default": "text" if text_first else "icon",
            "text": dict(decor(style), text=style["render"]) if style else None,
        }
    return table


def main():
    rows = load()
    with open(os.path.join(HERE, "actions.tsv"), encoding="utf-8") as f:
        actions = [line.split("\t")[0] for line in f]
    if found := problems(rows, actions):
        sys.exit("\n".join(found))
    keep = bundled(rows)
    table = actions_table(rows, actions)
    with open(FACES, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"icons": {r["name"]: decor(r) for r in keep}, "actions": table}, f,
                  indent=0, sort_keys=True, ensure_ascii=False)
    print(f"{len(rows)} icons, {len(keep)} bundled; {len(table)} of {len(actions)} actions have a face")


if __name__ == "__main__":
    main()

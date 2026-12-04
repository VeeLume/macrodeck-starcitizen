# Classify Star Citizen button icons

Goal: a table from Star Citizen game actions to the icons of the SCK3 icon pack (MIT, KVT KORP),
so a Macro Deck plugin can give a button the right icon without the user searching. You
classify icons by looking at them; a script merges your results later.

Folder (all paths below are in it):
`<review folder>`

- `sheets\sheet-NN.png`: up to 36 icons, each labelled `NN.i` in yellow below it, drawn white on
  black (the pack's white variant; the plugin tints them).
- `index.json`: label -> file name. The name is a hint from the pack's author: often right,
  sometimes misleading or misspelled ("gimball", "vehicules-salavage", "dorrs"). What the
  picture shows wins.
- `actions.tsv`: every game action of the installed build (LIVE 4.10), tab separated:
  `map::action`, action label, category. Read it once, whole, before matching.

## For each icon on your sheets

Look at the sheet image (Read it). Zoom into nothing; if an icon is unclear, read the single file
from `<SCK3 4.0.1>\Icons\SCK3_4-0-1_Icons_byKVT_V2_ffffff_white\<file>`.

Write one JSON object per line to `out\sheet-NN.jsonl` (create `out` if missing), one file per
sheet, every icon of the sheet included:

```json
{"label": "8.2", "file": "vehicles-cockpit_light-on-text.png", "kind": "text", "shows": "light bulb, words LIGHT ON, rounded frame", "text": "LIGHT ON", "state": "on", "actions": ["lights_controller::v_lights_on", "lights_controller::v_lights"], "confidence": "high", "note": ""}
```

- `kind`: `icon` (a symbol, maybe with a word), `text` (mainly words), `tile-part` (one piece of
  a picture spread over several buttons, e.g. a camera layout or a split logo), `decor` (no
  action: logo, spacer, blank, background, link to a website).
- `shows`: a few words on what is drawn. Mention a frame (rounded border) if there is one.
- `text`: the visible words exactly, `null` if none.
- `state`: `on` if the icon is the "active / on / enabled" look of something (a word ON, a filled
  or framed variant next to a plain one with the same name), `off` if it is explicitly the off
  look, else `null`.
- `actions`: up to 4 `map::action` values from `actions.tsv` this icon is meant for, best first.
  Only values that exist in the file, spelled exactly. Prefer the action whose label matches the
  picture and words; a toggle and its on/off actions may all be listed. Same action in several
  maps (e.g. `spaceship_*` and `vehicle_*`): list each. Empty list when nothing fits (decor,
  menus that are not game actions, emotes the build lacks).
- `confidence`: `high` (picture and action clearly match), `medium`, `low` (a guess).
- `note`: anything a reviewer should know, e.g. "pairs with 8.1", "part of a 3x3 picture
  8.3-8.11", "no such action in 4.10", or "".

Do not invent actions. Do not skip icons. Keep `shows` short. When done, reply with the sheets
you wrote, the number of icons each, and the icons you were least sure about (labels).

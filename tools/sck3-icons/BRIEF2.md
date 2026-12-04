# Second pass: style, pairs and a new name for every SCK3 icon

The SCK3 icon pack (MIT, KVT KORP) will ship inside a Macro Deck plugin as a bundled icon pack. The plugin
draws some looks itself, so the pack keeps only what the plugin cannot draw. This pass records, per icon,
what it is made of, which icon it pairs with, and a new name in one scheme. A script merges the results.

Folder (all paths are in it): `target\icon-review`

- `sheets\sheet-NN.png`: up to 36 icons, each labelled `NN.i` in yellow, white on black.
- `classified.json`: the first pass, one object per icon (`label`, `file`, `kind`, `shows`, `text`,
  `state`, `actions`). Read the rows of your sheets; the `actions` say what the icon is for.
- `features.json`: measured per label. `frame`: `standard` (the usual full rounded frame), `none` (nothing
  near the edge), `other` (anything else: half frames, glow, fill). `grey_fill`: share of the inside that
  is the flat grey (127) of an "on" icon; above 0.3 means on.
- Single icons, when a sheet is unclear:
  `<SCK3 4.0.1>\Icons\SCK3_4-0-1_Icons_byKVT_V2_ffffff_white\<file>`

## What to record

Write one JSON object per line to `out2\sheet-NN.jsonl`, every icon of the sheet, in label order:

```json
{"label": "4.2", "name": "flight.gear-down", "content": "glyph-text", "look": "plain", "frame": "none", "glyph": "ship with gear and down arrow", "text": "GEAR DOWN", "render": null, "pair": {"label": "4.6", "as": "down"}, "base": null, "bundle": true, "note": ""}
```

- `content`, what is drawn inside the button:
  - `text`: words only, plain (`SAVE VIEW 01`, `SALVG MODE`).
  - `boxed`: words where at least one word sits in a drawn rectangle (`[CPLD]`, `[GEAR]`, `SET [SLV] MODE`).
    No pictogram.
  - `glyph-text`: a pictogram plus words.
  - `glyph`: a pictogram, no words.
  - `tile-part`: one piece of a picture spread over several buttons.
  - `decor`: logo, background, spacer, help text, link.
- `look`: `plain`; `highlight` (white glow inside the frame, often with diagonal corner lines: 1.5, 1.6,
  1.20, 19.26); `on` (the flat grey fill, see `grey_fill`).
- `frame`: `none`, `full` (rounded frame all round), `open-left` / `open-right` / `open-top` /
  `open-bottom` (the frame is missing on that side, so it joins a neighbour, as DOF- 1.3 and FOV- 1.4),
  `other`. Frame and fill are drawn by the plugin later; they never go into the name.
- `glyph`: a few words on the pictogram, `null` if none.
- `text`: the visible words exactly, uppercase as drawn, `null` if none.
- `render`: for `text` and `boxed` only, the text the plugin should draw instead of the image:
  one line per drawn line joined by `\n`, a boxed word in square brackets: `SET\n[SLV]\nMODE`,
  `[CPLD]`, `SALVG\nMODE`. Else `null`.
- `pair`: the counterpart icon when two icons are meant as a couple: up/down, in/out, plus/minus, next/prev,
  on/off, open/close, lock/unlock, deploy/retract, left/right. `{"label": "<other>", "as": "<this one's side>"}`,
  using the words above for `as`. Only couples of the same style; `null` otherwise. Pairs may cross sheets:
  use `classified.json` to find the other one.
- `base`: for an `on` or `highlight` icon, the label of the same icon in its plain look when the pack has one
  (`3.27` has base `3.26`). Else `null`.
- `bundle`: `true` for `glyph` and `glyph-text` icons in `plain` or `highlight` look. `false` for `text`,
  `boxed`, `decor`, `tile-part`, and for an `on` icon that has a `base`. An `on` icon without a base is
  `true`.
- `note`: anything a reviewer should know, or `""`.

## Naming scheme

Give every icon a `name`, also those not bundled (the plugin uses them as keys too).

`<area>.<subject>[.<variant>]`, lowercase ASCII letters, digits and `-`, dots only as separators, at most
48 characters.

- `area`, exactly one of:
  `camera` (advanced camera controls), `view` (views, zoom, head look), `flight` (movement, HUD, docking,
  landing, quantum, master modes), `power` (power, power triangle, capacitors), `weapons`, `missiles`,
  `defense` (shields, countermeasures), `targeting`, `scanning` (scanning, radar, ping), `mining`,
  `salvage`, `turret`, `seat` (seat and operator modes), `mfd`, `cockpit` (lights, doors, ports, cockpit
  systems), `onfoot`, `emote`, `social` (chat, accept/decline, hailing), `mobiglas`, `voip` (VOIP, FOIP,
  head tracking), `settings`, `ui` (general UI, menus, map), `nav` (deck navigation: pages, next/prev, home, settings), `misc` (stopwatch, yes/no, anything else),
  `decor`.
  Pick by what the icon does in the game, not by the old file name (`vehicules-salavage` is `salvage`).
- `subject`: kebab-case game words, spelled out, no abbreviations from the image (`salvage-mode`, not
  `salvg-mode`; `decoupled`, not `cpld`). The object first, then what happens to it, then a number:
  `gear-down`, `fov-minus`, `view-save-03`, `shield-front-plus`. Numbers with two digits.
  Fixed words for couples: `up`/`down`, `left`/`right`, `in`/`out`, `plus`/`minus` (also for
  increase/decrease and `+`/`-`), `next`/`prev`, `open`/`close`, `lock`/`unlock`, `deploy`/`retract`,
  `max`/`min`, `yes`/`no`, `on`/`off` (only when the icon shows the word or a switch, never for the grey fill).
  Never: `icon`, `text`, `button`, a colour, `copy`, a version number, the frame.
- `variant` only for a second drawing of the same subject: `highlight` for the highlight look, `on` for an
  `on` icon (`flight.decoupled.on`), `text` for a `text` icon and `boxed` for a `boxed` icon when a
  `glyph`/`glyph-text` icon has the same subject (`flight.gear.boxed` next to `flight.gear`), `alt`,
  `alt2` for other second drawings.
- Same subject, same look twice (true duplicates, e.g. `social-general-accept` and `social-general_accept`):
  give both the same name and say `duplicate of <label>` in `note`; the merge keeps one.

Do not skip icons. Keep `glyph` short. When done, reply with the sheets you wrote, icons per sheet, and the
labels you were unsure about with one line each.

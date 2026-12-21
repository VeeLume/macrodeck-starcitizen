# SCK3 icons

How the icons of the StarCitizen Kommand Kontrol Kit (SCK3, MIT, KVT KORP, see
`LICENSE-SCK3.txt`) become the plugin's bundled icon pack and its action table. The pictures
themselves are not in the repository: 782 are from release 4.0.1, 61 from release v3.0 (icons
4.0.1 dropped, such as LAMP and the aim modes).

| File | What it is |
|------|------------|
| `icons.jsonl` | One reviewed line per icon: what it shows, its style, its name and its game actions. **Edit this one.** |
| `actions.tsv` | The game actions the icons were matched to (LIVE 4.10): `map::action`, category, name |
| `icons.py` | Checks `icons.jsonl` and writes the table the plugin embeds, `crates/sc-core/assets/sck3-faces.json` |
| `build_pack.py` | Builds `bundle/icon-packs/sck3.macroDeckIconPack`. Needs cargo, Pillow and the SCK3 download |
| `sck3.py` | Finds the pictures in the folders `SCK3_ICONS` lists |

After a change to `icons.jsonl` run `python icons.py`. Rebuild the pack as well if a name, a style or
`bundle` changed; the command is in the repository's README.

The pack holds each picture without the frame, glow and ornament the plugin draws itself. They are
taken out with the plugin's own drawing (the `render_layers` example of `sc-core`).

## Fields

| Field | Meaning |
|-------|---------|
| `label` | A fixed id for the icon, used by `pair` and `base` |
| `file` | The picture's name in the SCK3 download |
| `name` | The name in the pack, see below |
| `content` | `text` (words only), `boxed` (words, at least one in a drawn box), `glyph-text`, `glyph`, `tile-part` (a piece of a picture spread over several buttons), `decor` |
| `look` | `plain`, `highlight` (white glow inside the frame) or `on` (flat grey fill) |
| `frame` | `none`, `full`, `open-left` and the other sides, `sides`, or `other` for one the plugin cannot draw, which stays in the picture |
| `ornament` | `none`, `brackets`, `brackets-wide`, `brackets-in`, `crosshair`, `diagonals`, `cross` |
| `glyph`, `text` | What is drawn, in words, and the words on it |
| `render` | For `text` and `boxed`: what the plugin writes instead of the picture. `\n` breaks a line, `[WORD]` draws a box |
| `pair` | The counterpart and which side this one is, such as `up`, `on` or `open` |
| `base` | For an `on` or `highlight` icon: the same icon in its plain look |
| `bundle` | Whether the picture goes into the pack. Texts do not, the plugin draws them |
| `actions` | Its game actions, best match first |
| `on_state_for` | Actions on which this picture shows the on state |
| `demote` | Puts the icon behind the others of its actions |
| `note` | Anything a reviewer should know. A second copy of a drawing has the same name and `duplicate of <label>` here |

## Names

`<area>.<subject>[.<variant>]`: lowercase letters, digits and `-`, at most 48 characters.

- **area:** what the icon is for in the game, one of the list in `icons.py`.
- **subject:** game words spelled out, the object first, then what happens to it, then a two-digit
  number: `gear-down`, `fov-minus`, `view-save-03`. Never a colour, a version or the frame.
- **variant:** only for a second drawing of the same subject: `highlight`, `on`, `text`, `boxed`,
  `alt`, `alt2`.

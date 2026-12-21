# Your own fonts, styles and key rules

The plugin reads these files from `%APPDATA%\icu.veelume.starcitizen`. Create the ones you want; a
`generator.toml` may be there already if you used the Stream Deck plugin. A file that cannot be read
is skipped, and the plugin's log in Macro Deck says why. Only a mistake in `generator.toml` stops
Generate binds, which then shows the reason.

| File | What it does |
|------|--------------|
| `fonts\*.ttf`, `fonts\*.otf` | Fonts to pick for texts |
| `styles\*.toml` | Styles: colours, border and text size |
| `labels\*.toml` | Label modes: how a name is shortened and written |
| `abbreviations.toml` | Your own short forms of words |
| `generator.toml` | Which keys Generate binds may use |

**Restart the plugin after a change** in the folders and in `abbreviations.toml`: they are read once
when it starts. `generator.toml` is read each time you generate.

The new entries then show up in the lists *Style*, *Label mode* and *Font* of a button. The setup
offers the styles and label modes for all buttons under *Button faces*.

## A style

`styles\amber.toml`. Its file name is its id, so do not rename it while buttons use it. Every line is
optional: what you leave out is as in the built-in *Default* style. Only a `[border]` needs all the
values of its type.

```toml
name = "Amber"
bg = "#141008"
text_color = "#ffb000"
font = "my-font"        # a file in fonts, without .ttf
font_size_max = 28.0
font_size_min = 10.0
max_lines = 3
max_width = 124.0       # a button is 144 wide
line_height = 1.4

[border]
type = "solid"          # or "none", "vignette" (width, radius, color), "fill" (radius)
thickness = 2.0
radius = 25.0
color = "#ffb000"
```

Colours are `#rrggbb`, or `#rrggbbaa` with transparency.

## A label mode

`labels\short.toml`. The steps run from top to bottom.

```toml
name = "Short and loud"

[[steps]]
type = "replace"
words = { Quantum = "QT", Configuration = "Setup" }

[[steps]]
type = "regex"
pattern = "\\s*\\(.*\\)"
with = ""

[[steps]]
type = "fit-abbreviate"

[[steps]]
type = "uppercase"
```

| Step | What it does |
|------|--------------|
| `uppercase`, `lowercase`, `title-case` | Changes the letters |
| `abbreviate` | Uses the short form of every word that has one |
| `fit-abbreviate` | Uses short forms only as far as the text needs them to fit |
| `replace` | Replaces single words, whatever their case |
| `regex` | Replaces what a [regular expression](https://docs.rs/regex/latest/regex/#syntax) matches |

## Short forms

`abbreviations.toml` adds to the built-in short forms, or replaces the one of the same word. With a
higher `priority`, a word is shortened earlier by `fit-abbreviate`.

```toml
[words]
COUNTERMEASURES = "CM"
TARGETING = { short = "TGT", priority = 20 }
```

## Which keys Generate binds may use

`generator.toml`. Every line is optional, and what you leave out stays as it is built in. A list you
write replaces the built-in one completely, so start from the lists here, which are the built-in
ones, and change what you need.

```toml
# Keys and modifiers to hand out, by the game's names for them
candidate_keys = [
  "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
  "np_0", "np_1", "np_2", "np_3", "np_4", "np_5", "np_6", "np_7", "np_8", "np_9",
  "np_add", "np_subtract", "np_multiply", "np_divide", "np_period",
  "insert", "delete", "home", "end", "pgup", "pgdn",
  "minus", "equals", "semicolon", "apostrophe", "lbracket", "rbracket", "backslash",
  "comma", "period", "slash",
  "up", "down", "left", "right",
]
candidate_modifiers = ["lctrl", "rctrl", "lalt", "ralt", "lshift", "rshift"]

# Combinations never to use: Windows has them
deny_combos = ["lalt+f4", "lctrl+lalt+delete", "lctrl+insert", "lshift+insert", "lshift+delete"]

# Action maps that get no key: they do nothing in the game
skip_maps = [
  "spaceship_auto_weapons", "hacking", "debug", "IFCS_controls", "flycam",
  "character_customizer", "RemoteRigidEntityController", "server_renderer",
]
```

Each action gets a key that no other action uses at the same time. More than 400 actions need one, so
with only a few keys and modifiers many stay without; the result of Generate binds says how many.

Two more settings are only for the case that the game changes its categories:
`category_groups` lists which of the game's categories are active together, and
`category_overrides` puts an action map into another category. Leave them out to get the plugin's
own rules, which are updated with it.

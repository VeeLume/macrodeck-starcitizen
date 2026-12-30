# Changelog

## Unreleased

### Fixed

- **A press that cannot reach the game now says so** instead of reporting success. It fails when
  Star Citizen is not the active window, or runs as administrator while Macro Deck does not, and the
  message says what to do. A Toggle then keeps the state it had.
- **The contract objective no longer says Completed between two steps.** It says *Waiting for the next
  step* until the game sends one.
- **The contract objective no longer shows `%ls`**, which the game sends in place of some counters.

## 0.2.0

### Added

- **The plugin tells you about a newer version of itself** and installs it at the press of a button,
  once you confirm it in Macro Deck. It asks GitHub once a day. Turn that off in the last step of the
  setup if you do not want it.

## 0.1.1

### Fixed

- **Actions that need a long press or a double tap now work.** They got only a short tap, for example
  self-destruct, autoland, respawn and the default key of master mode.
- **Generate binds no longer gives one key to two actions in ground vehicles and turrets.** Generate
  and load the profile again to get new keys. Keys from an earlier profile that the game already saved
  as yours stay, so choose *Ignore my own bindings* if you have no others, or clear them in the game.
- **Seat modes switch each other off.** After Mining and then Guns, only Guns shows as on.
- **The plugin finds a newly installed game or channel by itself**, without a restart.
- **The channel you select is kept after a restart**, so PTU stays PTU.
- Right after you switch the channel, a press no longer sends a key of the old one.
- Line breaks you write in a title stay, titles with four or more lines fit on the button, and
  `[WORD]` draws a box in every style.
- Actions that a button cannot press, such as the axes of mouse, stick and head tracking, are no
  longer in the list and get no generated key.
- A key can no longer stay down when two presses overlap or one fails.
- Buttons are drawn anew after you change your own styles, fonts or label modes.
- A style file without an `id` no longer replaces the *Default* style. It is now a style of its own,
  named after the file: pick it again where you used it as *Default*.

### Changed

- The toggle *Gimbal Lock* is now called *Gimbals*, because its on state means they move.
- `sc_telemetry_problem` says what to do when the game refuses the passphrase.
- [Your own fonts, styles and key rules](https://github.com/VeeLume/macrodeck-starcitizen/blob/main/docs/customizing.md)
  are now described, with examples.

## 0.1.0

The first release of Star Citizen for Macro Deck.

### What it does

- **Every action of the game as a button.** The keys are read from your own installation and follow
  the changes you make in the game.
- **Toggle buttons for more than 60 systems.** Landing gear, headlights, doors, ship power and a few
  others show what the game itself reports, so they stay right when you use the keyboard instead.
- **403 icons made for Star Citizen**, matched to the game's actions. Style, text and font can be
  changed for all buttons at once or for a single one.
- **Live variables** for your ship, money, contract, travel, health and surroundings. `sc_activity`
  says in a few words what you are doing, and `sc_warning` names the most urgent problem.
- **A setup that does the work.** It turns on the game's live data and writes a keybinding profile
  with a free key for every action that has none. It only writes files if you pick that.

### Install

1. Download the `.macroDeckPlugin` file below.
2. In Macro Deck, open Integrations, choose *Add an integration* and then *Install from file…*.
3. Open the plugin's setup and follow it. Restart the game if you turned on the live data there.

You need Windows, [Macro Deck 3](https://macro-deck.app) and, for the live data, Star Citizen 5.0 or
later. The [README](https://github.com/VeeLume/macrodeck-starcitizen#readme) shows how to make the
first button and lists all variables.

### Good to know

- About 4 in 10 of the game's actions have no key by default. A button for one of them does nothing
  until the setup or *Generate binds* gives it a key.
- The game tells almost nothing about ground vehicles. Toggles show what the button last set there.
- If presses do not reach the game, it probably runs as administrator. Run Macro Deck as
  administrator too.

The bundled icons come from the StarCitizen Kommand Kontrol Kit (SCK3) by Kommander Kornelius Von
Tastik, KVT KORP. This plugin is unofficial fan-made content, not affiliated with the Cloud Imperium
group of companies.

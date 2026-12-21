# Changelog

## Unreleased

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

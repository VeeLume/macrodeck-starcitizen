# Star Citizen

Press any Star Citizen keybinding from Macro Deck, switch ship systems and show live game data.

A [Macro Deck 3](https://macro-deck.app) plugin built on
[`macrodeck-lib`](https://github.com/veelume/deck-kit). Windows only.

## Setup

Open the plugin's setup in Macro Deck. It writes files only if you pick that, and skips what is
already done:

1. **Telemetry:** adds the two lines to the game's `user.cfg` that make it tell the plugin about
   your ship, money and contract. Restart the game afterwards.
2. **Keys:** writes a keybinding profile with a free key for every action that has none, and
   shows how to load it in the game. Without a key a button does nothing.
3. **Button faces:** style, label mode, background and how a Toggle looks.

## What it does

- **Execute binding** presses the keyboard or mouse binding of any Star Citizen action,
  picked by category and action in the order of the game's keybinding settings. *Send*
  chooses a tap, or key down / key up for actions that act while held (put Key down on the
  button's press and Key up on its release).
- **Toggle** switches one of 65 prepared systems (gear, lights, doors, power, modes, ...): a
  press sends the action for the other state, or the toggle action where that has no key. The
  state is the game's where telemetry shows it, else what the plugin last set; put *Correct the
  shown state* on a long press to fix that without sending anything. *Switch on* and *Switch off*
  never do the opposite: put two of them on one button to start power and thrusters with a
  single press. The button gets the state, is
  drawn dimmed while off (or, with *Toggle look* in the setup, gets *Background when on* while
  on), and the picked icon's *on*
  version if the folder has one (`esp-icon` and `esp-on-icon`), or the one picked as *Icon when
  on*. Telemetry shows landing gear, VTOL, master mode, doors, headlights, ESP, gimbals, and the
  power of all, thrusters, shields and weapons; the System list says *follows the game* for these.
  Those are *Not available* and drawn faint while you are in no vehicle; a press then sends the
  toggle key. In ground vehicles, where the game tells nothing, and without telemetry they show
  what was last set.
- **Faces:** Execute binding and Toggle can be a button's icon: an image from your icon folder (best
  matches listed first), or a title or the action's name, rendered. Both kinds share one
  background, so they can be mixed. The plugin's setup in Macro Deck asks for the style, label
  mode and background; a button can override style, label mode and font.
  Generate binds and Switch installation show the channel, version and number of binds. Your
  own fonts, styles, label modes and abbreviations go into `%APPDATA%\icu.veelume.starcitizen`.
- **Show icon or text** gives a button the same look without pressing anything: pick an icon
  or write a text, and use the action as the button's icon. The text is fixed; Macro Deck does
  not fill in variables there.
- **Generate binds** writes a profile that gives every action without a keyboard binding a free
  key, for you to import in the game's keybinding settings. Your own rebinds are in it
  unchanged. `generator.toml` in `%APPDATA%\icu.veelume.starcitizen` changes which keys it
  may use. A previous profile of the same name is kept as `.bak`.
- **Switch installation** selects LIVE, PTU, … (or the next one) and reloads its bindings.
- **Variables:**

  | Variable | Value |
  |----------|-------|
  | `sc_channel`, `sc_version`, `sc_build` | The installation in use |
  | `sc_install_state` | `ready`, `patching` or `needs_repair`, as the RSI Launcher sees it |
  | `sc_running` | Whether the game is running |
  | `sc_bindings_loaded` | Whether the bindings are ready |
  | `sc_bindings_status` | `not_loaded`, `loading`, `waiting` (for the launcher), `loaded` or `failed` |
  | `sc_bindings_error` | Why they failed or wait; empty otherwise |
  | `sc_actions_total`, `sc_actions_unbound` | Actions that can be picked, and those without a keyboard or mouse binding |

While the launcher updates an installation, its bindings wait and load when it is done.
Bindings you change in the game are loaded within a few seconds of the game saving them.

- **Telemetry variables**, from the game's own local stream (read-only, `127.0.0.1:2942`).
  Since 5.0 the game serves it with these two lines in `user.cfg` in the installation's folder
  (e.g. `StarCitizen\LIVE\user.cfg`). The setup adds them, or do it yourself; create the file if
  there is none:

  ```
  grpc.client.server.enabled = true
  server.game.telemetry.enabled = 1
  ```

  The stream also wants the passphrase the game saves in the profile; the plugin reads it
  from the installation the launcher started last. `sc_telemetry` is `off` without either, and
  `sc_telemetry_problem` says what to do. A value the game does not send right now is unavailable.

  | Variables | What |
  |-----------|------|
  | `sc_activity` | What you are doing in a few words: `Flying Anvil Arrow`, `Quantum to Levski`, `On foot`, `In menu`, `Game closed` |
  | `sc_warning` | The most urgent problem, e.g. `Shields down` or `Hydrogen low`; empty when all is well |
  | `sc_auec`, `sc_session_earned`, `sc_session_spent`, `sc_session_net`, `sc_session_per_hour`, `sc_last_payout`, `sc_session_time` | Your money, and what came in and went out this session |
  | `sc_contract`, `sc_contract_giver`, `sc_contract_objective`, `sc_contract_progress` | The tracked contract; empty without one |
  | `sc_place`, `sc_star_system`, `sc_jurisdiction`, `sc_armistice`, `sc_crime_stat` | Where you are and which law applies |
  | `sc_shields`, `sc_hull`, `sc_doors_open` | Your ship's condition |
  | `sc_mode`, `sc_mode_ready`, `sc_quantum`, `sc_quantum_destination`, `sc_quantum_time_left`, `sc_quantum_spool`, `sc_quantum_fuel` | Travel |
  | `sc_game_state`, `sc_telemetry`, `sc_telemetry_problem` | `closed`, `menu`, `loading` or `in_game`; `live`, `idle` (connected without data) or `off`; and why the game sends nothing |
  | `sc_locomotion`, `sc_role`, `sc_ship`, `sc_ship_class`, `sc_vehicle_kind` | Your seat and vehicle |
  | `sc_speed`, `sc_vertical_speed`, `sc_altitude`, `sc_radar_altitude`, `sc_heading`, `sc_g_force`, `sc_g_limit`, `sc_hydrogen`, `sc_boost`, `sc_boosting`, `sc_landed`, `sc_gear`, `sc_vtol`, `sc_g_safe`, `sc_esp`, `sc_cruise` | Flight |
  | `sc_lights`, `sc_power_plants`, `sc_power_engines`, `sc_power_weapons`, `sc_power_shields`, `sc_power_coolers`, `sc_power_sensors`, `sc_power_life_support`, `sc_weapons_powered`, `sc_weapons_total`, `sc_gimbals_locked`, `sc_decoys`, `sc_noise` | Systems |
  | `sc_health`, `sc_oxygen`, `sc_hunger`, `sc_thirst`, `sc_heart_rate`, `sc_body_temperature` | You |
  | `sc_atmosphere_density`, `sc_pressure`, `sc_breathable`, `sc_gravity`, `sc_radiation`, `sc_external_temperature` | Environment |

  A session starts with the game and goes on when you are back within 15 minutes, so a crash
  does not reset it. Every rise of the balance counts as earned, also a sale or money from a
  friend. Money keeps its last value while the game is closed, and the contract while it loads.

  Known limits: altitude exists only inside an atmosphere, heading and fuel only in the pilot
  seat, the speed not in quantum travel. In ground vehicles the game sends only the seat, so
  only `sc_ship` and `sc_vehicle_kind` (`ground`) work there. `sc_g_safe` was never seen to change.

Installations are found from the RSI Launcher's data, so launch a channel once from the
launcher. Bindings come from that installation's `Data.p4k` with your own changes
(`actionmaps.xml`) applied. If presses do not reach the game, Star Citizen probably runs
elevated: run Macro Deck as administrator too.

## Layout

| Path | Purpose |
|------|---------|
| `crates/sc-core/` | Star Citizen keybindings without any deck platform: parse `defaultProfile.xml`, apply `actionmaps.xml`, labels, and turning a binding into input. Uses [sc-holotable](https://github.com/VeeLume/sc-holotable) for installations, `Data.p4k` and `global.ini`. |
| `src/` | The Macro Deck plugin: actions, variables, the loader and the state they answer from |
| `bundle/` | Package source: manifest, icon, build recipe, the bundled SCK3 icon pack (`icon-packs/`) |
| `tools/sck3-icons/` | How the SCK3 icons were classified and named, and the script that builds the icon pack |

## Building another action

`src/actions/execute_binding.rs` is the pattern for an action on top of the bindings:

- read the loaded bindings from the `Bindings` extension (`state.rs`) — never load in a
  host call, the loader thread keeps them current;
- find a game action with `ParsedBindings::find(map, action)`, its binding with
  `GameAction::executable_binding()`, and send it with `sc_core::executor::send`;
- show labels through `sc_core::labels` (localization keys resolved against the loaded
  `LocaleMap`, so they follow the game's texts);
- add the action in `src/main.rs`.

`cargo run -p sc-core --example dump_maps` lists the installed build's categories in game
order.

## Development

Needs the Macro Deck plugin CLI (`dotnet tool install --global MacroDeck.Plugin.Cli --prerelease`).

```powershell
cargo test --workspace
```

One test loads the installed Star Citizen build and skips itself without one.

```powershell
cargo clippy --all-targets --workspace -- -D warnings
```

Run against the Macro Deck on this machine (Developer Mode on; approve the pairing once):

```powershell
macrodeck-plugin run --executable bundle\out\win-x64\macrodeck-starcitizen.exe --state-directory target\md-state
```

Build the installable package into `dist\`:

```powershell
.\scripts\pack.ps1
```

Run the conformance suite against it. It executes the plugin's actions for real, so point
`APPDATA` at an empty folder: the plugin then finds no installation to act on.

```powershell
$env:APPDATA = (New-Item -ItemType Directory -Force target/no-appdata).FullName; macrodeck-plugin test --artifact (Get-Item dist\*.macroDeckPlugin).FullName
```

Use a shell of its own for that: the variable stays set.

Release (version bump, tag and push; GitHub Actions publishes the package):

```powershell
cargo release patch --execute
```

Print the game's raw telemetry fields as they change while it runs (stop with Ctrl-C);
`SC_PROBE` narrows it to paths containing one of its words, and `SC_GAME_DIR` names the
installation whose passphrase it uses (e.g. `<StarCitizen>\LIVE`):

```powershell
$env:SC_PROBE = 'power,weapons'; cargo test probe_live -- --ignored --nocapture
```

Rebuild the bundled icon pack from the SCK3 download (Python with Pillow, e.g. through `uv`).
`SCK3_ICONS` lists the pack's white icon folders, 4.0.1 first, then v3.0 for the icons 4.0.1
dropped; `merge2.py` turns the reviewed sheets in `out2/` into `styled.json` and the action table
`table2.json`:

```powershell
$env:SCK3_ICONS = '<SCK3 4.0.1>\Icons\SCK3_4-0-1_Icons_byKVT_V2_ffffff_white;<SCK3_IconPack_v3-0-260212_white_original>'; cd tools\sck3-icons; uv run --with pillow python merge2.py; uv run --with pillow python build_pack.py ..\..\bundle\icon-packs\sck3.macroDeckIconPack
```

Replay a telemetry capture of sc-grpc's `probe-game-telemetry` through the variables:

```powershell
$env:SC_CAPTURE = 'frames.bin'; cargo test replay_a_capture -- --ignored --nocapture
```

## Credits

Rendered faces use **UAV OSD Sans Mono** by [Nicholas Kruse](https://nicholaskruse.com)
([font page](https://nicholaskruse.com/work/uavosd)), free for personal and commercial use
per the author.

The bundled icon pack is made from the **StarCitizen Kommand Kontrol Kit (SCK3)** by
Kommander Kornelius Von Tastik, KVT KORP, under the MIT license, Copyright (c) 2024 KVT KORP /
Hyper Ultra ([license](bundle/icon-packs/LICENSE-SCK3.txt), [Discord](https://discord.com/invite/krWnxzWGfp)).
The icons are renamed and sorted by game action. The plugin draws their frames, glow and corner
lines itself, so the pack holds the pictures without them.

Star Citizen®, Roberts Space Industries® and Cloud Imperium® are registered trademarks of Cloud
Imperium Rights LLC. This plugin is unofficial fan-made content, not affiliated with the Cloud
Imperium group of companies.

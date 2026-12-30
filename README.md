# Star Citizen for Macro Deck

Press any Star Citizen keybinding from Macro Deck, switch ship systems and show live game data.

- **Every action of the game** as a button, with its key read from your own installation
- **Toggle buttons** that show whether a system is on, for gear, doors, lights and power straight
  from the game
- **403 icons** made for Star Citizen, matched to the game's actions
- **Live variables** for your ship, money, contract, travel and more

Needs Windows, [Macro Deck 3](https://macro-deck.app) and Star Citizen 5.0 or later for the live
data. The plugin reads the game's files and its local telemetry, and it presses keys like a keyboard
does. It writes to the game's folder only when you ask it to, and it does not touch your account.
Once a day it asks GitHub for a newer version of itself, which you can turn off in its setup.

## Getting started

1. **Install:** download the `.macroDeckPlugin` file from the
   [releases](https://github.com/VeeLume/macrodeck-starcitizen/releases). In Macro Deck, open
   Integrations, choose *Add an integration* and then *Install from file…*. Start the game once from
   the RSI Launcher if you never did: that is how the plugin finds it.
2. **Set up:** open the plugin's setup in Macro Deck. It skips what is already done, and it only
   writes files if you pick that:
   - *Telemetry* adds two lines to the game's `user.cfg` that make the game send live data.
     Restart the game afterwards.
   - *Keys* writes a keybinding profile with a free key for every action that has none, and shows
     how to load it in the game. About 4 in 10 actions have no key by default, and a button for
     one of those does nothing.
   - *Button faces* sets the look of all buttons.
   - *Updates* sets whether the plugin looks for a newer version of itself.
3. **Make a button:** add the action **Execute binding** or **Toggle** to a button, pick what it
   does, and choose the same action as the button's icon provider to get its icon. For a Toggle,
   choose it as the state provider too.

## Actions

### Execute binding

Presses the keyboard or mouse binding of a game action. The list has the actions in the order of
the game's keybinding settings, and you can search it by name, category or key.

For an action that acts while held, set *Send* to **Key down** on the button's press and to
**Key up** on its release.

### Toggle

Switches one of more than 60 prepared systems, such as gear, lights, doors, power or modes. *Press*
decides what a press does:

| Press | What it does |
|-------|--------------|
| Switch the system | Switches to the other state |
| Switch on, Switch off | Never does the opposite. Put two on one button to start power and thrusters with a single press |
| Correct the shown state | Sends nothing, only changes what the button shows. Best on a long press |

Systems that say *follows the game* in the list show what the game reports: landing gear, VTOL,
master mode, doors, headlights, ESP, gimbals, and the power of the ship, thrusters, shields and
weapons. While you are in no vehicle they are *Not available* and drawn faint; a press then sends
the toggle key. The game tells nothing about ground vehicles, so there they show what the button
last set, as all other systems always do.

### Show icon or text

Gives a button the same look without doing anything when pressed. The text is fixed; Macro Deck
does not fill in variables there.

### Generate binds

Writes the keybinding profile of the setup again, under a name you choose. Your own bindings stay
as they are, and a previous profile of the same name is kept as `.bak`. Load it in the game's
keybinding settings.

### Switch installation

Selects LIVE, PTU or another channel, or the next one, and loads its bindings. The choice is kept
after a restart.

## Icons and looks

A button shows the icon you pick for it, else the action's own icon, else its name as text. Icons
of the bundled SCK3 pack and texts share the same style, so they can be mixed. Icons of other packs
are shown as they are. Style, label mode and font can be changed per button.

You can add your own fonts, styles and label modes, and choose which keys Generate binds may use.
[Your own fonts, styles and key rules](docs/customizing.md) shows the files with examples. Restart
the plugin after adding one.

## Variables

Use them in Macro Deck as `{{ vars.sc_ship }}`. A value the game does not send right now is
unavailable.

| Variables | What they show |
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
| `sc_channel`, `sc_version`, `sc_build` | The installation in use |
| `sc_install_state` | `ready`, `patching` or `needs_repair`, as the RSI Launcher sees it |
| `sc_running` | Whether the game is running |
| `sc_bindings_loaded` | Whether the bindings are ready |
| `sc_bindings_status` | `not_loaded`, `loading`, `waiting` (for the launcher), `loaded` or `failed` |
| `sc_bindings_error` | Why they failed or wait; empty otherwise |
| `sc_actions_total`, `sc_actions_unbound` | Actions that can be picked, and those without a keyboard or mouse binding |

Good to know:

- **Money:** a session starts with the game and goes on when you are back within 15 minutes, so a
  crash does not reset it. Every rise of the balance counts as earned, also a sale or money from a
  friend. Money keeps its last value while the game is closed.
- **Flight:** altitude exists only inside an atmosphere, heading and fuel only in the pilot seat,
  and speed not in quantum travel.
- **Ground vehicles:** the game only sends the seat, so only `sc_ship` and `sc_vehicle_kind`
  (`ground`) work there.

## Updates

When a newer version is out, Macro Deck shows a notification once, and the plugin's page under
Integrations says so until you have it. **Install** there downloads the new version from GitHub and
checks it. Macro Deck then asks you to confirm it, as it does for every plugin from a file. Your
buttons and settings stay.

The plugin never installs anything without that confirmation. To stop it from asking GitHub, turn
off *Look for updates* in the last step of its setup.

## When something does not work

| Problem | What to do |
|---------|------------|
| "Star Citizen is not the active window" | Keys go to the window you clicked last. Click into the game, then press the button on your deck. Testing an action in Macro Deck on the same PC always shows this, because Macro Deck is the active window then |
| "Star Citizen runs as administrator" | Windows blocks keys to it from a normal program. Quit Macro Deck and start it as administrator too, or start the game without administrator rights |
| A button does nothing | The action may have no key. The list shows `[no key]`; the setup or Generate binds gives it one |
| No live data | Look at `sc_telemetry_problem`, and open the setup to turn telemetry on. Restart the game afterwards |
| No installation found | Start the channel once from the RSI Launcher. The plugin notices it within a minute |
| Bindings are missing after a patch | They load once the launcher is done. `sc_bindings_error` says what it is waiting for |

Bindings you change in the game are loaded within a few seconds of the game saving them.

To turn telemetry on by hand, add these lines to `user.cfg` in the channel's folder, e.g.
`StarCitizen\LIVE\user.cfg`. Create the file if there is none:

```
grpc.client.server.enabled = true
server.game.telemetry.enabled = 1
```

The data comes from the game on your own computer (`127.0.0.1:2942`) and is not sent anywhere.

## For developers

### Layout

| Path | Purpose |
|------|---------|
| `crates/sc-core/` | Star Citizen keybindings without any deck platform: parse `defaultProfile.xml`, apply `actionmaps.xml`, labels, and turning a binding into input. Uses [sc-holotable](https://github.com/VeeLume/sc-holotable) for installations, `Data.p4k` and `global.ini`. |
| `src/` | The Macro Deck plugin: actions, variables, the loader and the state they answer from |
| `bundle/` | Package source: manifest, icon, build recipe, the bundled SCK3 icon pack (`icon-packs/`) and its licence (`licenses/`). `licenses.ps1` adds those of the built-in libraries during the build |
| `docs/customizing.md` | The files users can add: fonts, styles, label modes and key rules |
| `tools/sck3-icons/` | The reviewed list of the SCK3 icons, and the scripts that build the action table and the icon pack from it |

### Building another action

`src/actions/execute_binding.rs` is the pattern for an action on top of the bindings:

- read the loaded bindings from the `Bindings` extension (`state.rs`). Never load in a
  host call: the loader thread keeps them current;
- find a game action with `ParsedBindings::find(map, action)`, its binding with
  `GameAction::executable_binding()`, and send it with `sc_core::executor::send`;
- show labels through `sc_core::labels` (localization keys resolved against the loaded
  `LocaleMap`, so they follow the game's texts);
- add the action in `src/main.rs`.

`cargo run -p sc-core --example dump_maps` lists the installed build's categories in game
order.

### Development

Needs the Macro Deck plugin CLI (`dotnet tool install --global MacroDeck.Plugin.Cli`).

```powershell
cargo test --workspace
```

Some tests load the installed Star Citizen build and skip themselves without one.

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

Release (version bump, tag and push; GitHub Actions publishes the package). Write what is new under
`## Unreleased` in `CHANGELOG.md` first: it becomes the text of the release page.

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
dropped. `icons.py` checks the reviewed list `icons.jsonl` and writes the table the plugin embeds:

```powershell
$env:SCK3_ICONS = '<SCK3 4.0.1>\Icons\SCK3_4-0-1_Icons_byKVT_V2_ffffff_white;<SCK3_IconPack_v3-0-260212_white_original>'; cd tools\sck3-icons; uv run python icons.py; uv run --with pillow python build_pack.py ..\..\bundle\icon-packs\sck3.macroDeckIconPack
```

Replay recorded telemetry through the variables (a file of the stream's messages, each after its
length):

```powershell
$env:SC_CAPTURE = 'frames.bin'; cargo test replay_a_capture -- --ignored --nocapture
```

## Credits

**Icons:** the bundled pack is made from the **StarCitizen Kommand Kontrol Kit (SCK3)** by
Kommander Kornelius Von Tastik, KVT KORP, Copyright (c) 2024 KVT KORP / Hyper Ultra, MIT license
([text](bundle/licenses/LICENSE-SCK3.txt), [Discord](https://discord.com/invite/krWnxzWGfp)). The
icons are renamed and sorted by game action. The plugin draws their frames, glow and corner lines
itself, so the pack holds the pictures without them.

**Font:** texts use **UAV OSD Sans Mono** by [Nicholas Kruse](https://nicholaskruse.com/work/uavosd),
which its author offers for personal and commercial use
([DaFont](https://www.dafont.com/uav-osd-sans.font)).

**Libraries:** the package contains `licenses/THIRD-PARTY-LICENSES.txt` with the licences of all
libraries built into the plugin.

The plugin itself is under the [MIT license](LICENSE).

Star Citizen®, Roberts Space Industries® and Cloud Imperium® are registered trademarks of Cloud
Imperium Rights LLC. This plugin is unofficial fan-made content, not affiliated with the Cloud
Imperium group of companies.

# Star Citizen

Bridge Star Citizen keybindings with Macro Deck.

A [Macro Deck 3](https://macro-deck.app) plugin built on
[`macrodeck-lib`](https://github.com/veelume/deck-kit). Windows only.

## What it does

- **Execute binding** presses the keyboard or mouse binding of any Star Citizen action,
  picked by category and action in the order of the game's keybinding settings. *Send*
  chooses a tap, or key down / key up for actions that act while held (put Key down on the
  button's press and Key up on its release).
- **Faces:** Execute binding can be a button's icon: an image from your icon folder (best
  matches listed first), or a title or the action's name, rendered. Both kinds share one
  background, so they can be mixed. The plugin's setup in Macro Deck asks for the icon folder,
  style, label mode and background; a button can override style, label mode and font.
  Generate binds and Switch installation show the channel, version and number of binds. Your
  own fonts, styles, label modes and abbreviations go into `%APPDATA%\icu.veelume.starcitizen`.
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
  The game serves it when the RSI Launcher was started with
  `GRPC_CLIENT_SERVER_ENABLED=true` in its environment; `sc_telemetry` is `off` without it.
  A value the game does not send right now is unavailable.

  | Variables | What |
  |-----------|------|
  | `sc_telemetry` | `off`, `idle` (no data, e.g. loading) or `live` |
  | `sc_locomotion`, `sc_role`, `sc_ship`, `sc_ship_class`, `sc_vehicle_kind` | Where you are |
  | `sc_speed`, `sc_vertical_speed`, `sc_altitude`, `sc_radar_altitude`, `sc_heading`, `sc_g_force`, `sc_g_limit`, `sc_hydrogen`, `sc_boost`, `sc_boosting`, `sc_landed`, `sc_gear`, `sc_vtol`, `sc_g_safe`, `sc_esp` | Flight |
  | `sc_lights`, `sc_power_plants`, `sc_power_engines`, `sc_power_weapons`, `sc_power_shields`, `sc_power_coolers`, `sc_power_sensors`, `sc_power_life_support`, `sc_gimbals_locked`, `sc_decoys`, `sc_noise` | Systems |
  | `sc_health`, `sc_oxygen`, `sc_hunger`, `sc_thirst`, `sc_heart_rate`, `sc_body_temperature`, `sc_auec` | You |
  | `sc_atmosphere_density`, `sc_pressure`, `sc_breathable`, `sc_gravity`, `sc_radiation`, `sc_external_temperature` | Environment |

  Known limits (LIVE 4.10): the speed is wrong in quantum travel, altitude exists only
  inside an atmosphere, heading and hydrogen only in the pilot seat, and `sc_g_safe` was
  never seen to change.

Installations are found from the RSI Launcher's data, so launch a channel once from the
launcher. Bindings come from that installation's `Data.p4k` with your own changes
(`actionmaps.xml`) applied. If presses do not reach the game, Star Citizen probably runs
elevated: run Macro Deck as administrator too.

## Layout

| Path | Purpose |
|------|---------|
| `crates/sc-core/` | Star Citizen keybindings without any deck platform: parse `defaultProfile.xml`, apply `actionmaps.xml`, labels, and turning a binding into input. Uses [sc-holotable](https://github.com/VeeLume/sc-holotable) for installations, `Data.p4k` and `global.ini`. |
| `src/` | The Macro Deck plugin: actions, variables, the loader and the state they answer from |
| `bundle/` | Package source: manifest, icon, build recipe |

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

Replay a telemetry capture of sc-grpc's `probe-game-telemetry` through the variables:

```powershell
$env:SC_CAPTURE = 'frames.bin'; cargo test replay_a_capture -- --ignored --nocapture
```

## Credits

Rendered faces use **UAV OSD Sans Mono** by [Nicholas Kruse](https://nicholaskruse.com)
([font page](https://nicholaskruse.com/work/uavosd)), free for personal and commercial use
per the author.

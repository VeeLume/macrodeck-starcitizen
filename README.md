# Star Citizen

Bridge Star Citizen keybindings with Macro Deck.

A [Macro Deck 3](https://macro-deck.app) plugin built on
[`macrodeck-lib`](https://github.com/veelume/deck-kit). Windows only.

## What it does

- **Execute binding** presses the keyboard or mouse binding of any Star Citizen action,
  picked by category and action in the order of the game's keybinding settings. *Send*
  chooses a tap, or key down / key up for actions that act while held (put Key down on the
  button's press and Key up on its release).
- **Switch installation** selects LIVE, PTU, … (or the next one) and reloads its bindings.
- **Variables** `sc_channel`, `sc_version` and `sc_bindings_loaded` show which installation
  is in use and whether its bindings are ready.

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

Run the conformance suite against it:

```powershell
macrodeck-plugin test --artifact (Get-Item dist\*.macroDeckPlugin).FullName
```

Release (version bump, tag and push; GitHub Actions publishes the package):

```powershell
cargo release patch --execute
```

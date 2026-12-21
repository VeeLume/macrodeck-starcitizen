//! The `{{ vars.sc_* }}` variables: which installation is in use, whether the
//! game runs, how the bindings stand, and the game's telemetry
//! (crate::telemetry). Answered from state; whoever writes it asks for a
//! refresh when something changes.

use macrodeck_lib::prelude::*;
use sc_core::Installation;

use crate::binding;
use crate::state::{Bindings, Game, Installs};
use crate::telemetry;

pub struct ScVariables;

impl VariableProvider for ScVariables {
    fn variables(&self, _cx: &Context) -> Vec<VariableDefinition> {
        use VariableType::{Boolean, Numeric, Text};
        let define = |id, name, ty, display, description| {
            VariableDefinition::new(id, name, ty)
                .display_name(display)
                .description(description)
        };
        let plain = vec![
            define(
                "channel",
                "sc_channel",
                Text,
                "Star Citizen channel",
                "The installation whose bindings are in use, e.g. LIVE or PTU",
            ),
            define(
                "version",
                "sc_version",
                Text,
                "Star Citizen version",
                "The game version of that installation",
            ),
            define(
                "build",
                "sc_build",
                Text,
                "Star Citizen build",
                "The build number of that installation",
            ),
            define(
                "install-state",
                "sc_install_state",
                Text,
                "Installation state",
                "ready, patching or needs_repair, as the RSI Launcher sees it",
            ),
            define(
                "running",
                "sc_running",
                Boolean,
                "Star Citizen running",
                "Whether the game is running",
            ),
            define(
                "bindings-loaded",
                "sc_bindings_loaded",
                Boolean,
                "Bindings loaded",
                "Whether the keybindings are ready to execute",
            ),
            define(
                "bindings-status",
                "sc_bindings_status",
                Text,
                "Bindings status",
                "not_loaded, loading, waiting (for the launcher), loaded or failed",
            ),
            define(
                "bindings-error",
                "sc_bindings_error",
                Text,
                "Bindings error",
                "Why the bindings failed to load or are waiting; empty otherwise",
            ),
            define(
                "actions-total",
                "sc_actions_total",
                Numeric,
                "Actions",
                "How many Star Citizen actions can be picked",
            )
            .decimal_places(0),
            define(
                "actions-unbound",
                "sc_actions_unbound",
                Numeric,
                "Unbound actions",
                "How many of them have no keyboard or mouse binding",
            )
            .decimal_places(0),
        ];
        plain.into_iter().chain(telemetry::definitions()).collect()
    }

    fn read(&self, cx: &Context, id: &str) -> VariableReading {
        let installs = cx.try_ext::<Installs>().map(|i| i.snapshot());
        let current = installs.as_deref().and_then(|i| i.current());
        let bindings = cx.try_ext::<Bindings>().map(|b| b.snapshot());
        let game = cx.try_ext::<Game>();
        let counts = || {
            let loaded = bindings.as_ref()?.loaded()?;
            let (total, unbound) = binding::counts(loaded);
            Some((total as f64, unbound as f64))
        };
        match id {
            "channel" => VariableReading::of(current.map(|i| i.channel.display_name().to_string())),
            "version" => VariableReading::of(current.map(version)),
            "build" => VariableReading::of(current.map(build)),
            "install-state" => VariableReading::of(
                current
                    .and(game)
                    .and_then(|g| g.install_state())
                    .map(|s| s.id().to_string()),
            ),
            "running" => VariableReading::of(game.and_then(|g| g.running())),
            "bindings-loaded" => {
                VariableReading::of(bindings.as_ref().map(|b| b.loaded().is_some()))
            }
            "bindings-status" => {
                VariableReading::of(bindings.as_ref().map(|b| b.status_id().to_string()))
            }
            "bindings-error" => {
                VariableReading::of(bindings.as_ref().map(|b| b.error().to_string()))
            }
            "actions-total" => VariableReading::of(counts().map(|(total, _)| total)),
            "actions-unbound" => VariableReading::of(counts().map(|(_, unbound)| unbound)),
            _ => telemetry::read(cx, id).unwrap_or_else(VariableReading::unavailable),
        }
    }
}

/// The version to show: the launcher's label (`4.10.3-live.12345678`) when
/// discovery read it, else the build manifest's short version.
pub fn version(install: &Installation) -> String {
    install
        .launcher_version_label
        .clone()
        .unwrap_or_else(|| install.short_version().to_string())
}

/// The build number: the changelist the launcher shows, else the build id.
fn build(install: &Installation) -> String {
    let manifest = &install.manifest;
    manifest
        .changelist
        .clone()
        .unwrap_or_else(|| manifest.build_id.clone())
}

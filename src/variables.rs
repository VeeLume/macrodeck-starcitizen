//! `{{ vars.sc_channel }}`, `{{ vars.sc_version }}` and
//! `{{ vars.sc_bindings_loaded }}`: which installation is in use and whether
//! its bindings are ready. Answered from state; the loader asks for a refresh.

use macrodeck_lib::prelude::*;
use sc_core::Installation;

use crate::state::{Bindings, Installs};

pub struct ScVariables;

impl VariableProvider for ScVariables {
    fn variables(&self, _cx: &Context) -> Vec<VariableDefinition> {
        vec![
            VariableDefinition::new("channel", "sc_channel", VariableType::Text)
                .display_name("Star Citizen channel")
                .description("The installation whose bindings are in use: LIVE, PTU, …"),
            VariableDefinition::new("version", "sc_version", VariableType::Text)
                .display_name("Star Citizen version")
                .description("The game version of that installation"),
            VariableDefinition::new(
                "bindings-loaded",
                "sc_bindings_loaded",
                VariableType::Boolean,
            )
            .display_name("Bindings loaded")
            .description("Whether the keybindings are ready to execute"),
        ]
    }

    fn read(&self, cx: &Context, id: &str) -> VariableReading {
        let installs = cx.try_ext::<Installs>().map(|i| i.snapshot());
        let current = installs.as_deref().and_then(|i| i.current());
        match id {
            "channel" => VariableReading::of(current.map(|i| i.channel.display_name().to_string())),
            "version" => VariableReading::of(current.map(version)),
            "bindings-loaded" => VariableReading::of(
                cx.try_ext::<Bindings>()
                    .map(|b| b.snapshot().loaded().is_some()),
            ),
            _ => VariableReading::unavailable(),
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

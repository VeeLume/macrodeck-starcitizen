//! Star Citizen for Macro Deck 3: execute keybindings, choose the installation.

mod actions;
mod loader;
mod state;
mod variables;

use std::sync::Arc;

use macrodeck_lib::prelude::*;

/// Must equal `id` in `bundle/manifest.json`.
const PLUGIN_ID: &str = "icu.veelume.starcitizen";

fn main() -> anyhow::Result<()> {
    let _guard = init(PLUGIN_ID);

    // Find the installations and load bindings once at start; the session
    // reads the variables when it opens, so nothing waits on the host.
    let hooks = AppHooks::new().append(|cx, ev| {
        if let HookEvent::Init = ev {
            loader::spawn_reload(cx, true);
        }
    });

    let plugin = Plugin::new()
        .identity("Star Citizen", env!("CARGO_PKG_VERSION"))
        .add_action(actions::execute_binding::ExecuteBinding)
        .add_action(actions::switch_installation::SwitchInstallation)
        .add_variables(variables::ScVariables)
        .add_extension(Arc::new(state::Installs::default()))
        .add_extension(Arc::new(state::Bindings::default()))
        .set_hooks(hooks);

    run_plugin(plugin)
}

#[cfg(test)]
mod tests {
    use super::PLUGIN_ID;

    const MANIFEST: &str = include_str!("../bundle/manifest.json");

    #[test]
    fn manifest_matches_the_code() {
        for (key, value) in [("id", PLUGIN_ID), ("version", env!("CARGO_PKG_VERSION"))] {
            assert!(
                MANIFEST.contains(&format!("\"{key}\": \"{value}\"")),
                "bundle/manifest.json: {key} should be {value}"
            );
        }
        let executable = format!("/{}.exe\"", env!("CARGO_PKG_NAME"));
        assert!(
            MANIFEST.contains(&executable),
            "bundle/manifest.json: the entrypoint should end in {executable}"
        );
    }
}

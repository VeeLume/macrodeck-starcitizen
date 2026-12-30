//! Star Citizen for Macro Deck 3: execute keybindings, show each action's
//! face, choose the installation.

mod actions;
mod adapters;
mod background;
mod binding;
mod faces;
mod focus;
mod loader;
mod session;
mod setup;
mod state;
mod summary;
mod systems;
mod telemetry;
#[cfg(test)]
mod ui_text;
mod updates;
mod user_file;
mod variables;

use std::sync::Arc;

use macrodeck_lib::prelude::*;

/// Must equal `id` in `bundle/manifest.json`.
const PLUGIN_ID: &str = "icu.veelume.starcitizen";

fn main() -> anyhow::Result<()> {
    let _guard = init(PLUGIN_ID);

    // Load bindings and faces once at start, and the face settings whenever
    // a session opens or the user changes them. All on threads of their own:
    // hooks run on the runtime thread.
    let hooks = AppHooks::new().append(|cx, ev| match ev {
        HookEvent::Init => {
            loader::spawn_reload(cx, true);
            faces::spawn_load_kit(cx);
        }
        HookEvent::SessionOpened { .. } | HookEvent::ConfigChanged => {
            faces::spawn_load_settings(cx);
            loader::spawn_hint(cx);
            updates::spawn_load_settings(cx);
        }
        HookEvent::IconPacksReady { .. } => {
            faces::spawn_map_icons(cx);
        }
        _ => {}
    });

    let user_file = |name: &str| faces::user_dir().map(|dir| dir.join(name));
    let plugin = Plugin::new()
        .identity("Star Citizen", env!("CARGO_PKG_VERSION"))
        .add_action(actions::execute_binding::ExecuteBinding)
        .add_action(actions::toggle::Toggle)
        .add_action(actions::switch_installation::SwitchInstallation)
        .add_action(actions::generate_binds::GenerateBinds)
        .add_action(actions::show_face::ShowFace)
        .add_variables(variables::ScVariables)
        .add_adapter(adapters::game_watch::GameWatch)
        .add_adapter(adapters::telemetry::TelemetryReader)
        .add_adapter(updates::UpdateCheck)
        .add_issues(updates::UpdateIssue)
        .setup_flow(
            SetupFlowProvider::new(setup::Setup::default)
                .single_entry()
                .optional(),
        )
        .add_extension(Arc::new(state::Installs::load(user_file("channel.json"))))
        .add_extension(Arc::new(state::Bindings::default()))
        .add_extension(Arc::new(state::Game::default()))
        .add_extension(Arc::new(state::Remembered::default()))
        .add_extension(Arc::new(telemetry::Telemetry::default()))
        .add_extension(Arc::new(session::Session::load(user_file("session.json"))))
        .add_extension(Arc::new(faces::Faces::default()))
        .add_extension(Arc::new(updates::Updates::load(user_file("updates.json"))))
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

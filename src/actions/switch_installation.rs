//! Choose which Star Citizen installation (LIVE, PTU, …) the bindings come
//! from. The `sc_channel` and `sc_version` variables show the choice.

use macrodeck_lib::prelude::*;
use sc_core::Channel;
use serde_json::{Map, Value};

use crate::faces::installation_face;
use crate::loader::spawn_reload;
use crate::state::Installs;

const NEXT: &str = "next";
const RESCAN: &str = "rescan";

#[derive(Default)]
pub struct SwitchInstallation;

impl ActionStatic for SwitchInstallation {
    const ID: &'static str = "switch-installation";
}

impl Action for SwitchInstallation {
    fn id(&self) -> &str {
        Self::ID
    }

    fn definition(&self) -> ActionDefinition {
        ActionDefinition::new("Switch installation")
            .description(
                "Selects the Star Citizen channel whose bindings the plugin uses, and reloads them",
            )
            .param(
                Param::dynamic_choice("channel", "Installation")
                    .required()
                    .default_value(NEXT),
            )
            .provides_icon()
    }

    /// Channel and version of the installation in use.
    fn icon(&self, cx: &Context, _parameters: &Map<String, Value>) -> Option<IconSnapshot> {
        Some(installation_face(cx, false)?.snapshot())
    }

    fn icon_content(
        &self,
        cx: &Context,
        _parameters: &Map<String, Value>,
        version: &str,
    ) -> Option<IconContent> {
        installation_face(cx, false)?.content(cx, version)
    }

    fn execute(&self, cx: &Context, req: &ExecuteRequest) -> ActionResult {
        let Some(installs) = cx.try_ext::<Installs>() else {
            return ActionResult::failed("The plugin is not set up.");
        };
        match req.str_param("channel").unwrap_or(NEXT) {
            RESCAN => spawn_reload(cx, true),
            NEXT => {
                if installs.select_next().is_none() {
                    return no_installations(&installs);
                }
                spawn_reload(cx, false);
            }
            name => {
                let Some(channel) = Channel::from_str_loose(name) else {
                    return ActionResult::failed_with(
                        ActionError::InvalidParameter,
                        format!("Unknown channel {name}."),
                    );
                };
                if !installs.select(channel) {
                    return ActionResult::failed_with(
                        ActionError::NotFound,
                        format!("{} is not installed.", channel.display_name()),
                    );
                }
                spawn_reload(cx, false);
            }
        }
        ActionResult::Success
    }

    fn options(&self, cx: &Context, req: &OptionsRequest) -> OptionsResult {
        if req.parameter != "channel" {
            return OptionsResult::default();
        }
        let mut options = vec![
            (NEXT.to_string(), "Next installation".to_string()),
            (RESCAN.to_string(), "Find installations again".to_string()),
        ];
        if let Some(installs) = cx.try_ext::<Installs>() {
            options.extend(installs.snapshot().installs.iter().map(|i| {
                (
                    i.channel.lowercase_name().to_string(),
                    format!(
                        "{} ({})",
                        i.channel.display_name(),
                        crate::variables::version(i)
                    ),
                )
            }));
        }
        OptionsResult::new(options)
    }
}

fn no_installations(installs: &Installs) -> ActionResult {
    let reason = installs
        .snapshot()
        .error
        .clone()
        .unwrap_or_else(|| "Launch a channel once from the RSI Launcher.".into());
    ActionResult::failed_with(
        ActionError::NotFound,
        format!("No Star Citizen installation found. {reason}"),
    )
}

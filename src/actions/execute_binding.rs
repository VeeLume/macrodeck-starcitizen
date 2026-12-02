//! Press a Star Citizen keybinding.
//!
//! A building block for a button's flows: each press kind runs its own flow,
//! so this action sends one phase, a tap or the key going down or up (for
//! game actions that act while held).

use macrodeck_lib::prelude::*;
use sc_core::executor::Phase;
use serde_json::{Map, Value};

use crate::binding::{self, binding_options, category_options};
use crate::faces::{FaceOverrides, FaceSource, Faces, icon_options, look_options};
use crate::state::Bindings;

#[derive(Default)]
pub struct ExecuteBinding;

impl ActionStatic for ExecuteBinding {
    const ID: &'static str = "execute-binding";
}

impl Action for ExecuteBinding {
    fn id(&self) -> &str {
        Self::ID
    }

    fn definition(&self) -> ActionDefinition {
        ActionDefinition::new("Execute binding")
            .description("Presses the keyboard or mouse binding of a Star Citizen action")
            .risk(RiskCategory::Input)
            .param(
                Param::dynamic_choice("category", "Category")
                    .searchable()
                    .placeholder("All categories")
                    .description("Narrows the action list; leave empty to search all actions"),
            )
            .param(
                Param::dynamic_choice("binding", "Action")
                    .searchable()
                    .required()
                    .placeholder("Search actions"),
            )
            .param(
                Param::choice(
                    "phase",
                    "Send",
                    &[
                        ("tap", "Press and release"),
                        ("down", "Key down"),
                        ("up", "Key up"),
                    ],
                )
                .default_value("tap")
                .description(
                    "Use Key down on press and Key up on release for actions that act while held",
                ),
            )
            .param(
                Param::dynamic_choice("icon", "Icon")
                    .searchable()
                    .placeholder("Rendered label")
                    .description(
                        "An image from the icon folder set up for the plugin, best matches first. \
                         Empty renders the title. Shown when the button uses this action as its icon.",
                    ),
            )
            .param(
                Param::text("title", "Title")
                    .placeholder("Auto from the action's name")
                    .description("Rendered when no icon is picked; \\n breaks the line"),
            )
            .param(Param::dynamic_choice("style", "Style").placeholder("Plugin default"))
            .param(Param::dynamic_choice("labelMode", "Label mode").placeholder("Plugin default"))
            .param(Param::dynamic_choice("font", "Font").placeholder("Style default"))
            .provides_icon()
    }

    fn execute(&self, cx: &Context, req: &ExecuteRequest) -> ActionResult {
        let phase = match req.str_param("phase") {
            Some("down") => Phase::Down,
            Some("up") => Phase::Up,
            _ => Phase::Tap,
        };
        match binding::fire(cx, req.str_param("binding").unwrap_or_default(), phase) {
            Ok(()) => ActionResult::Success,
            Err(e) => e.into(),
        }
    }

    fn options(&self, cx: &Context, req: &OptionsRequest) -> OptionsResult {
        if matches!(req.parameter.as_str(), "style" | "labelMode" | "font") {
            return look_options(cx, &req.parameter);
        }
        let Some(state) = cx.try_ext::<Bindings>().map(|b| b.snapshot()) else {
            return OptionsResult::default();
        };
        let Some(loaded) = state.loaded() else {
            return OptionsResult::error(state.unavailable_reason());
        };
        let filter = req.filter.as_deref();
        match req.parameter.as_str() {
            "category" => OptionsResult::new(category_options(loaded, filter)),
            "binding" => {
                let category = req.str_param("category").filter(|c| !c.is_empty());
                OptionsResult::new(binding_options(loaded, category, filter))
            }
            "icon" => {
                let action = binding::find(loaded, req.str_param("binding").unwrap_or_default());
                icon_options(cx, loaded, action, filter)
            }
            _ => OptionsResult::default(),
        }
    }

    /// The selected action's face: the picked icon, else its title rendered.
    /// Only identifies it: cheap.
    fn icon(&self, cx: &Context, parameters: &Map<String, Value>) -> Option<IconSnapshot> {
        Some(face_source(cx, parameters)?.snapshot())
    }

    fn icon_content(
        &self,
        cx: &Context,
        parameters: &Map<String, Value>,
        version: &str,
    ) -> Option<IconContent> {
        face_source(cx, parameters)?.content(cx, version)
    }
}

/// The face of the action a button's parameters select, if it is known.
fn face_source(cx: &Context, parameters: &Map<String, Value>) -> Option<FaceSource> {
    let value = parameters.get("binding").and_then(Value::as_str)?;
    let bindings = cx.try_ext::<Bindings>()?.snapshot();
    let loaded = bindings.loaded()?;
    let action = binding::find(loaded, value)?;
    let faces = cx.try_ext::<Faces>()?.snapshot();
    let text = |name: &str| parameters.get(name).and_then(Value::as_str).unwrap_or("");
    let overrides = FaceOverrides {
        icon: text("icon"),
        title: text("title"),
        style: text("style"),
        label_mode: text("labelMode"),
        font: text("font"),
    };
    Some(FaceSource::for_action(&faces, loaded, action, &overrides))
}

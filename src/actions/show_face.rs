//! Show an icon or a rendered text on a button, and do nothing else.
//!
//! For buttons whose flows do something other than a Star Citizen binding, or
//! nothing: with this action as the button's icon they share the look of the
//! others.

use macrodeck_lib::prelude::*;
use serde_json::{Map, Value};

use crate::faces::{FaceOverrides, FaceSource, Faces, icon_options, look_options};

#[derive(Default)]
pub struct ShowFace;

impl ActionStatic for ShowFace {
    const ID: &'static str = "show-face";
}

impl Action for ShowFace {
    fn id(&self) -> &str {
        Self::ID
    }

    fn definition(&self) -> ActionDefinition {
        ActionDefinition::new("Show icon or text")
            .description(
                "Only a look for the button: an icon or a rendered text. Pressing it does nothing.",
            )
            .param(
                Param::dynamic_choice("icon", "Icon")
                    .searchable()
                    .placeholder("Rendered text")
                    .description("An image from the icon folder set up for the plugin"),
            )
            .param(Param::text("title", "Text").description(
                "Rendered when no icon is picked; \\n breaks the line. Variables are not filled in.",
            ))
            .param(Param::dynamic_choice("style", "Style").placeholder("Plugin default"))
            .param(Param::dynamic_choice("labelMode", "Label mode").placeholder("Plugin default"))
            .param(Param::dynamic_choice("font", "Font").placeholder("Style default"))
            .provides_icon()
    }

    fn execute(&self, _cx: &Context, _req: &ExecuteRequest) -> ActionResult {
        ActionResult::Success
    }

    fn options(&self, cx: &Context, req: &OptionsRequest) -> OptionsResult {
        match req.parameter.as_str() {
            "icon" => icon_options(cx, None, req.filter.as_deref()),
            other => look_options(cx, other),
        }
    }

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

fn face_source(cx: &Context, parameters: &Map<String, Value>) -> Option<FaceSource> {
    let faces = cx.try_ext::<Faces>()?.snapshot();
    FaceSource::chosen(&faces, &FaceOverrides::from_parameters(parameters))
}

//! Show an icon or a rendered text on a button, and do nothing else.
//!
//! For buttons whose flows do something other than a Star Citizen binding, or
//! nothing: with this action as the button's icon they share the look of the
//! others.

use macrodeck_lib::prelude::*;
use serde_json::{Map, Value};

use crate::faces::{
    FaceOverrides, FaceSource, Faces, decor_params, icon_name_param, icon_param, look_options,
};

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
        let def = ActionDefinition::new("Show icon or text")
            .description(
                "Only a look for the button: an icon or a rendered text. Pressing it does nothing.",
            )
            .param(icon_param(
                "An SCK3 icon gets the frame and look below; an icon of another pack is shown \
                 as it is.",
            ))
            .param(icon_name_param())
            .param(Param::text("title", "Text").description(
                "Rendered when no icon is picked; \\n breaks the line, [WORD] boxes a word. \
                 Variables are not filled in.",
            ));
        decor_params(def)
            .param(Param::dynamic_choice("style", "Style").placeholder("Plugin default"))
            .param(Param::dynamic_choice("labelMode", "Label mode").placeholder("Plugin default"))
            .param(Param::dynamic_choice("font", "Font").placeholder("Style default"))
            .provides_icon()
    }

    fn execute(&self, _cx: &Context, _req: &ExecuteRequest) -> ActionResult {
        ActionResult::Success
    }

    fn options(&self, cx: &Context, req: &OptionsRequest) -> OptionsResult {
        look_options(cx, &req.parameter, req.filter.as_deref())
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
    FaceSource::chosen(&faces, &FaceOverrides::from_parameters(parameters, &faces))
}

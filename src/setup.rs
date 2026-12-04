//! The plugin-wide settings, asked once in a setup flow: the icon folder and
//! the default key style, label mode and background of faces.

use std::path::Path;

use macrodeck_lib::prelude::*;
use sc_core::face::icons::list_icon_files;

use crate::faces::{
    BACKGROUND, BACKGROUND_ON, DEFAULT_BACKGROUND, DEFAULT_BACKGROUND_ON, DEFAULT_LABEL_MODE,
    DEFAULT_STYLE, Faces, ICON_FOLDER, LABEL_MODE, STYLE, TOGGLE_DIM, TOGGLE_LIT, TOGGLE_LOOK,
};

const STEP: &str = "faces";

#[derive(Default)]
pub struct FaceSetup;

impl SetupFlow for FaceSetup {
    fn start(&mut self, cx: &Context, _flow: &FlowContext) -> FlowResult {
        FlowResult::step(step(cx))
    }

    fn submit(
        &mut self,
        cx: &Context,
        _step_id: &str,
        input: &FlowInput,
        _flow: &FlowContext,
    ) -> FlowResult {
        let folder = input.str(ICON_FOLDER).unwrap_or_default().trim();
        if !folder.is_empty() {
            let path = Path::new(folder);
            if !path.is_dir() {
                return FlowResult::error(step(cx), "The icon folder does not exist.")
                    .field_error(ICON_FOLDER, "Choose an existing folder.");
            }
            if list_icon_files(path).is_empty() {
                return FlowResult::error(step(cx), "The icon folder holds no images.").field_error(
                    ICON_FOLDER,
                    "Choose the folder with the PNG files, e.g. one colour folder of the SCK3 pack.",
                );
            }
        }
        FlowResult::complete("Star Citizen")
    }
}

/// The form, with the styles and label modes loaded right now.
fn step(cx: &Context) -> FlowStep {
    let faces = cx.try_ext::<Faces>().map(|f| f.snapshot());
    let kit = faces.as_ref().map(|f| &f.kit);
    let styles: Vec<(String, String)> = kit
        .map(|k| {
            k.styles()
                .iter()
                .map(|s| (s.id.clone(), s.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    let modes: Vec<(String, String)> = kit
        .map(|k| {
            k.modes()
                .iter()
                .map(|m| (m.id.clone(), m.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    FlowStep::new(STEP)
        .title("Star Citizen button faces")
        .description(
            "Buttons show the icon you pick for them, or their action's name rendered in the \
             default style. Fonts, styles and label modes of your own go into \
             %APPDATA%\\icu.veelume.starcitizen (fonts, styles, labels).",
        )
        .field(
            Param::folder(ICON_FOLDER, "Icon folder")
                .description("Images named after actions, e.g. one colour folder of the SCK3 icon pack. Leave empty for rendered labels only."),
        )
        .field(choice(STYLE, "Default style", &styles, DEFAULT_STYLE))
        .field(choice(LABEL_MODE, "Default label mode", &modes, DEFAULT_LABEL_MODE))
        .field(
            Param::color(BACKGROUND, "Background")
                .default_value(DEFAULT_BACKGROUND)
                .description(
                    "Behind icons and rendered names alike. Empty lets each button's own background show.",
                ),
        )
        .field(
            Param::choice(
                TOGGLE_LOOK,
                "Toggle look",
                &[
                    (TOGGLE_DIM, "Off dimmed, on as usual"),
                    (TOGGLE_LIT, "On with its own background"),
                ],
            )
            .default_value(TOGGLE_DIM),
        )
        .field(
            Param::color(BACKGROUND_ON, "Background when on")
                .default_value(DEFAULT_BACKGROUND_ON)
                .description(
                    "For the look On with its own background: behind a Toggle button while its system is on.",
                ),
        )
}

fn choice(name: &str, label: &str, options: &[(String, String)], default: &str) -> Param {
    let borrowed: Vec<(&str, &str)> = options
        .iter()
        .map(|(v, l)| (v.as_str(), l.as_str()))
        .collect();
    Param::choice(name, label, &borrowed).default_value(default)
}

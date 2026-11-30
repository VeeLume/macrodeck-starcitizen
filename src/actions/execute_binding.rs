//! Press a Star Citizen keybinding.
//!
//! On Stream Deck the action owned the key and timed hold and double presses
//! itself. Here a button's press kinds each run their own flow, so this
//! action only sends one phase: a tap, or the key going down or up (for game
//! actions that act while held).

use macrodeck_lib::input::DefaultExecutor;
use macrodeck_lib::prelude::*;
use sc_core::executor::{Phase, binding_to_combo, send};
use sc_core::labels::{action_label, format_binding, map_label};
use sc_core::model::ActionMap;
use sc_core::{HIDDEN_ACTION_MAPS, LoadedBindings};

use crate::state::Bindings;

/// Separates map and action in the stored value: `spaceship_general::v_eject`.
const SEPARATOR: &str = "::";
/// The most options one answer carries; typing narrows the list.
const MAX_OPTIONS: usize = 250;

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
    }

    fn execute(&self, cx: &Context, req: &ExecuteRequest) -> ActionResult {
        let Some((map_name, action_name)) = req
            .str_param("binding")
            .and_then(|v| v.split_once(SEPARATOR))
        else {
            return ActionResult::failed_with(ActionError::InvalidParameter, "No action selected.");
        };
        let phase = match req.str_param("phase") {
            Some("down") => Phase::Down,
            Some("up") => Phase::Up,
            _ => Phase::Tap,
        };

        let Some(state) = cx.try_ext::<Bindings>().map(|b| b.snapshot()) else {
            return ActionResult::failed("The plugin is not set up.");
        };
        let Some(loaded) = state.loaded() else {
            return ActionResult::failed_with(
                ActionError::NotConnected,
                state.unavailable_reason(),
            );
        };
        let bindings = &loaded.bindings;
        let Some((_, action)) = bindings.find(map_name, action_name) else {
            return ActionResult::failed_with(
                ActionError::NotFound,
                format!("{action_name} is not in this build's bindings. Pick the action again."),
            );
        };
        let label = action_label(action, &loaded.locale);
        let Some(combo) = action
            .executable_binding()
            .and_then(|b| binding_to_combo(b, &bindings.activation_modes, action))
        else {
            return ActionResult::failed_with(
                ActionError::NotConfigured,
                format!("{label} has no keyboard or mouse binding."),
            );
        };

        match send(&DefaultExecutor::new(), &combo, phase) {
            Ok(()) => {
                tracing::debug!(%combo, ?phase, action = action_name, "sent");
                ActionResult::Success
            }
            Err(e) => ActionResult::failed(format!("Could not send {combo}: {e}")),
        }
    }

    fn options(&self, cx: &Context, req: &OptionsRequest) -> OptionsResult {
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
            _ => OptionsResult::default(),
        }
    }
}

/// The lowercase words of a search text.
fn search_words(filter: Option<&str>) -> Vec<String> {
    filter
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_lowercase)
        .collect()
}

/// The visible action maps.
fn visible_maps(loaded: &LoadedBindings) -> impl Iterator<Item = &ActionMap> {
    loaded
        .bindings
        .action_maps
        .iter()
        .filter(|m| !HIDDEN_ACTION_MAPS.contains(&m.name.as_ref()))
}

/// One option per category label, in the order the game's keybinding
/// settings show them (`defaultProfile.xml` order, a label placed where it
/// first appears). Maps that share a label (the game splits some categories)
/// become one option whose value lists their names, comma-separated: stable
/// across languages, unlike the label.
fn category_options(loaded: &LoadedBindings, filter: Option<&str>) -> Vec<(String, String)> {
    let words = search_words(filter);
    let mut by_label: Vec<(String, Vec<&str>)> = Vec::new();
    for map in visible_maps(loaded) {
        let label = map_label(map, &loaded.locale);
        match by_label.iter_mut().find(|(l, _)| *l == label) {
            Some((_, names)) => names.push(&map.name),
            None => by_label.push((label, vec![&map.name])),
        }
    }
    by_label
        .into_iter()
        .filter(|(label, _)| {
            let label = label.to_lowercase();
            words.iter().all(|w| label.contains(w))
        })
        .map(|(label, names)| (names.join(","), label))
        .collect()
}

/// `(value, label)` for every visible action in `category` (all categories
/// when `None`) matching all words of `filter`, in the game's settings order.
fn binding_options(
    loaded: &LoadedBindings,
    category: Option<&str>,
    filter: Option<&str>,
) -> Vec<(String, String)> {
    let words = search_words(filter);
    let in_category = |map: &ActionMap| match category {
        Some(names) => names.split(',').any(|n| n == map.name.as_ref()),
        None => true,
    };
    let locale = &loaded.locale;
    let mut options = Vec::new();
    for map in visible_maps(loaded).filter(|m| in_category(m)) {
        let map_text = map_label(map, locale);
        // `_long` variants are the long-press half of another action.
        for action in map.actions.iter().filter(|a| !a.name.ends_with("_long")) {
            let action_text = action_label(action, locale);
            let bind = action
                .executable_binding()
                .map(format_binding)
                .unwrap_or_else(|| "no keyboard bind".into());
            // Within one category the category name is noise.
            let label = match category {
                Some(_) => format!("{action_text} ({bind})"),
                None => format!("{action_text} — {map_text} ({bind})"),
            };
            let haystack =
                format!("{action_text} {map_text} {bind} {}", action.name).to_lowercase();
            if words.iter().all(|w| haystack.contains(w)) {
                options.push((format!("{}{SEPARATOR}{}", map.name, action.name), label));
                if options.len() == MAX_OPTIONS {
                    return options;
                }
            }
        }
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_core::parser::parse_default_profile;

    fn loaded() -> LoadedBindings {
        let xml = r#"<profile>
  <actionmap name="seat_general" UILabel="@ui_Seats">
    <action name="v_eject" keyboard="ralt+y"/>
    <action name="v_eject_long" keyboard="ralt+u"/>
  </actionmap>
  <actionmap name="seat_more" UILabel="@ui_Seats">
    <action name="v_exit" keyboard="u"/>
  </actionmap>
  <actionmap name="mining" UILabel="@ui_Mining">
    <action name="v_mining_mode" keyboard="m"/>
  </actionmap>
  <actionmap name="debug">
    <action name="d_crash" keyboard="f12"/>
  </actionmap>
</profile>"#;
        LoadedBindings {
            bindings: parse_default_profile(xml).unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn categories_keep_game_order_merge_shared_labels_and_hide_debug() {
        let options = category_options(&loaded(), None);
        assert_eq!(
            options,
            vec![
                ("seat_general,seat_more".to_string(), "Seats".to_string()),
                ("mining".to_string(), "Mining".to_string()),
            ]
        );
        assert_eq!(category_options(&loaded(), Some("min")).len(), 1);
    }

    #[test]
    fn a_category_narrows_the_actions() {
        let all = binding_options(&loaded(), None, None);
        assert_eq!(all.len(), 3, "debug map and _long variants are hidden");
        let seats = binding_options(&loaded(), Some("seat_general,seat_more"), None);
        let values: Vec<&str> = seats.iter().map(|(v, _)| v.as_str()).collect();
        assert_eq!(values, ["seat_general::v_eject", "seat_more::v_exit"]);
        assert_eq!(seats[0].1, "V Eject (RAlt+Y)");
        let searched = binding_options(&loaded(), None, Some("eject"));
        assert_eq!(searched.len(), 1);
    }
}

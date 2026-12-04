//! A game action picked in a form: its stored value (`map::action`), the
//! option lists that pick it, and pressing it.

use macrodeck_lib::input::DefaultExecutor;
use macrodeck_lib::prelude::*;
use sc_core::executor::{Phase, binding_to_combo, send};
use sc_core::labels::{action_label, format_binding, map_label};
use sc_core::model::{ActionMap, GameAction};
use sc_core::{HIDDEN_ACTION_MAPS, LoadedBindings};

use crate::state::Bindings;

/// Separates map and action in the stored value: `spaceship_general::v_eject`.
pub const SEPARATOR: &str = "::";
/// The most options one answer carries; typing narrows the list.
const MAX_OPTIONS: usize = 250;

/// The game action a stored value names, in the loaded bindings.
pub fn find<'a>(loaded: &'a LoadedBindings, value: &str) -> Option<&'a GameAction> {
    let (map, action) = value.split_once(SEPARATOR)?;
    loaded.bindings.find(map, action).map(|(_, a)| a)
}

/// Why a press did not happen, as an action's error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FireError {
    pub code: ActionError,
    pub message: String,
}

impl FireError {
    fn new(code: ActionError, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<FireError> for ActionResult {
    fn from(e: FireError) -> Self {
        ActionResult::failed_with(e.code, e.message)
    }
}

/// Press `phase` of the binding of the game action `value` names. Blocks for
/// as long as the activation mode holds the key.
pub fn fire(cx: &Context, value: &str, phase: Phase) -> Result<(), FireError> {
    let Some((map_name, action_name)) = value.split_once(SEPARATOR) else {
        return Err(FireError::new(
            ActionError::InvalidParameter,
            "No action selected.",
        ));
    };
    let Some(state) = cx.try_ext::<Bindings>().map(|b| b.snapshot()) else {
        return Err(FireError::new(
            ActionError::ProviderError,
            "The plugin is not set up.",
        ));
    };
    let Some(loaded) = state.loaded() else {
        return Err(FireError::new(
            ActionError::NotConnected,
            state.unavailable_reason(),
        ));
    };
    let bindings = &loaded.bindings;
    let Some((_, action)) = bindings.find(map_name, action_name) else {
        return Err(FireError::new(
            ActionError::NotFound,
            format!("{action_name} is not in this build's bindings. Pick the action again."),
        ));
    };
    let Some(combo) = action
        .executable_binding()
        .and_then(|b| binding_to_combo(b, &bindings.activation_modes, action))
    else {
        return Err(FireError::new(
            ActionError::NotConfigured,
            format!(
                "{} has no keyboard or mouse binding.",
                action_label(action, &loaded.locale)
            ),
        ));
    };
    send(&DefaultExecutor::new(), &combo, phase).map_err(|e| {
        FireError::new(
            ActionError::ProviderError,
            format!("Could not send {combo}: {e}"),
        )
    })?;
    tracing::debug!(%combo, ?phase, action = action_name, "sent");
    Ok(())
}

/// The lowercase words of a search text.
pub fn search_words(filter: Option<&str>) -> Vec<String> {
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

/// The actions of a map a user can pick. `_long` variants are the long-press
/// half of another action.
fn visible_actions(map: &ActionMap) -> impl Iterator<Item = &GameAction> {
    map.actions.iter().filter(|a| !a.name.ends_with("_long"))
}

/// How many actions can be picked, and how many of those have no keyboard or
/// mouse binding.
pub fn counts(loaded: &LoadedBindings) -> (usize, usize) {
    visible_maps(loaded)
        .flat_map(visible_actions)
        .fold((0, 0), |(total, unbound), action| {
            let missing = action.executable_binding().is_none();
            (total + 1, unbound + usize::from(missing))
        })
}

/// One option per category label, in the order the game's keybinding
/// settings show them (`defaultProfile.xml` order, a label placed where it
/// first appears). Maps that share a label (the game splits some categories)
/// become one option whose value lists their names, comma-separated: stable
/// across languages, unlike the label.
pub fn category_options(loaded: &LoadedBindings, filter: Option<&str>) -> Vec<(String, String)> {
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
pub fn binding_options(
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
        for action in visible_actions(map) {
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
    <action name="v_mining_gadget" keyboard=" " gamepad="a"/>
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
        assert_eq!(all.len(), 4, "debug map and _long variants are hidden");
        // What is counted is what can be picked; gamepad-only is unbound.
        assert_eq!(counts(&loaded()), (4, 1));
        let seats = binding_options(&loaded(), Some("seat_general,seat_more"), None);
        let values: Vec<&str> = seats.iter().map(|(v, _)| v.as_str()).collect();
        assert_eq!(values, ["seat_general::v_eject", "seat_more::v_exit"]);
        assert_eq!(seats[0].1, "V Eject (RAlt+Y)");
        let searched = binding_options(&loaded(), None, Some("eject"));
        assert_eq!(searched.len(), 1);
    }
}

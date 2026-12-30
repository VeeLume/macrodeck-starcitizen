//! A game action picked in a form: its stored value (`map::action`), the
//! option lists that pick it, and pressing it.

use macrodeck_lib::input::DefaultExecutor;
use macrodeck_lib::prelude::*;
use sc_core::executor::{KeyPress, Phase, binding_to_press, send};
use sc_core::labels::{action_label, format_binding, map_label};
use sc_core::model::{ActionMap, GameAction};
use sc_core::{HIDDEN_ACTION_MAPS, LoadedBindings};

use crate::focus;
use crate::state::Bindings;

/// Separates map and action in the stored value: `spaceship_general::v_eject`.
pub const SEPARATOR: &str = "::";
/// The most bytes of options one answer carries. A plugin message may be
/// 256 KiB (`ProtocolLimits.MaxMessageBytes`); the rest is room for the
/// envelope. All of a game's actions fit; past this, typing narrows the list.
const MAX_OPTIONS_BYTES: usize = 192 * 1024;
/// The JSON around one option: `{"value":"","label":""},`.
const OPTION_OVERHEAD_BYTES: usize = 24;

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
    pub fn new(code: ActionError, message: impl Into<String>) -> Self {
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
/// as long as the activation mode holds the key. Fails when the key would not
/// reach the game; a release always goes out, so that no key stays down.
pub fn fire(cx: &Context, value: &str, phase: Phase) -> Result<(), FireError> {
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
    let press = key_press(loaded, value)?;
    if phase != Phase::Up
        && let Some(obstacle) = focus::obstacle()
    {
        tracing::warn!(%press, ?obstacle, action = value, "not sent");
        return Err(obstacle.into());
    }
    send(&DefaultExecutor::new(), &press, phase).map_err(|e| {
        FireError::new(
            ActionError::ProviderError,
            format!("Could not send {press}: {e}"),
        )
    })?;
    tracing::debug!(%press, ?phase, action = value, "sent");
    Ok(())
}

/// The keys to press for the game action `value` names.
fn key_press(loaded: &LoadedBindings, value: &str) -> Result<KeyPress, FireError> {
    let Some((map_name, action_name)) = value.split_once(SEPARATOR) else {
        return Err(FireError::new(
            ActionError::InvalidParameter,
            "No action selected.",
        ));
    };
    let Some((_, action)) = loaded.bindings.find(map_name, action_name) else {
        return Err(FireError::new(
            ActionError::NotFound,
            format!("{action_name} is not in this build's bindings. Pick the action again."),
        ));
    };
    let label = action_label(action, &loaded.locale);
    if action.is_axis() {
        return Err(FireError::new(
            ActionError::InvalidParameter,
            format!("{label} is an axis and cannot be pressed by a button. Pick another action."),
        ));
    }
    let Some(binding) = action.executable_binding() else {
        return Err(FireError::new(
            ActionError::NotConfigured,
            format!("{label} has no keyboard or mouse binding."),
        ));
    };
    binding_to_press(binding, action).ok_or_else(|| {
        FireError::new(
            ActionError::NotConfigured,
            format!(
                "{label} is bound to {}, which the plugin cannot press.",
                format_binding(binding)
            ),
        )
    })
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
/// half of another action; a button cannot do an axis.
fn visible_actions(map: &ActionMap) -> impl Iterator<Item = &GameAction> {
    map.actions
        .iter()
        .filter(|a| !a.name.ends_with("_long") && !a.is_axis())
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

/// `(value, label)` for every visible action matching all words of `filter`
/// (in its name, category or bind), in the game's settings order.
pub fn binding_options(loaded: &LoadedBindings, filter: Option<&str>) -> Vec<(String, String)> {
    let words = search_words(filter);
    let locale = &loaded.locale;
    let mut options = Vec::new();
    let mut bytes = 0;
    for map in visible_maps(loaded) {
        let map_text = map_label(map, locale);
        for action in visible_actions(map) {
            let action_text = action_label(action, locale);
            let bind = action
                .executable_binding()
                .map(format_binding)
                .unwrap_or_else(|| "no key".into());
            let label = format!("{action_text} [{bind}] ({map_text})");
            let haystack =
                format!("{action_text} {map_text} {bind} {}", action.name).to_lowercase();
            if words.iter().all(|w| haystack.contains(w)) {
                let value = format!("{}{SEPARATOR}{}", map.name, action.name);
                bytes += value.len() + label.len() + OPTION_OVERHEAD_BYTES;
                if bytes > MAX_OPTIONS_BYTES {
                    tracing::debug!(shown = options.len(), "action list cut at the size limit");
                    return options;
                }
                options.push((value, label));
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
    <action name="v_mining_throttle" keyboard="maxis_z"/>
    <action name="v_mining_block" mouse="mouse1_2"/>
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
    fn the_search_matches_name_category_and_bind() {
        let all = binding_options(&loaded(), None);
        assert_eq!(
            all.len(),
            5,
            "debug map, _long variants and axes are hidden"
        );
        // What is counted is what can be picked; gamepad-only is unbound.
        assert_eq!(counts(&loaded()), (5, 1));
        let seats = binding_options(&loaded(), Some("seats"));
        let values: Vec<&str> = seats.iter().map(|(v, _)| v.as_str()).collect();
        assert_eq!(values, ["seat_general::v_eject", "seat_more::v_exit"]);
        assert_eq!(seats[0].1, "V Eject [RAlt+Y] (Seats)");
        assert_eq!(binding_options(&loaded(), Some("eject")).len(), 1);
        assert_eq!(binding_options(&loaded(), Some("ralt+y")).len(), 1);
    }

    #[test]
    fn what_cannot_be_pressed_says_why() {
        let error = |value| key_press(&loaded(), value).unwrap_err().message;
        assert_eq!(
            error("mining::v_mining_throttle"),
            "V Mining Throttle is an axis and cannot be pressed by a button. Pick another action."
        );
        assert_eq!(
            error("mining::v_mining_gadget"),
            "V Mining Gadget has no keyboard or mouse binding."
        );
        assert_eq!(
            error("mining::v_mining_block"),
            "V Mining Block is bound to MOUSE1_2, which the plugin cannot press."
        );
        assert!(error("mining::gone").contains("not in this build"));
        assert_eq!(error(""), "No action selected.");
        assert!(key_press(&loaded(), "seat_general::v_eject").is_ok());
    }

    /// The numbers of the installed build. Skips itself without the game.
    #[test]
    fn the_installed_build_can_be_pressed() {
        let Some(install) = sc_core::sc_discovery::discover()
            .ok()
            .and_then(|i| i.into_iter().next())
        else {
            return;
        };
        let (bindings, locale) = sc_core::load_defaults(&install).unwrap();
        let defaults = LoadedBindings {
            bindings,
            locale,
            ..Default::default()
        };
        let users = sc_core::load(&install).unwrap();
        for (whose, loaded) in [("defaults", &defaults), ("user", &users)] {
            let (listed, unbound) = counts(loaded);
            eprintln!("{whose}: {listed} listed, {unbound} without a key");
            let failing: Vec<String> = binding_options(loaded, None)
                .into_iter()
                .filter_map(|(value, _)| key_press(loaded, &value).err())
                .map(|e| e.message)
                .filter(|m| !m.contains("has no keyboard or mouse binding"))
                .collect();
            eprintln!("bound, but not possible: {failing:?}");
            assert!(failing.len() < 5, "{failing:?}");
        }
    }
}

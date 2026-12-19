//! The parsed keybinding data of one Star Citizen build.
//!
//! Labels are stored as localization keys and resolved at the call site
//! through [`crate::labels`], so a language switch needs no re-parse.

use std::collections::HashMap;
use std::sync::Arc;

/// Action maps a game update moved actions out of, and the map they went to:
/// `(from, to)`. 5.0 put the door and port actions that `spaceship_general` and
/// `vehicle_general` both listed into `seat_general`.
pub const MOVED_ACTIONS: &[(&str, &str)] = &[
    ("spaceship_general", "seat_general"),
    ("vehicle_general", "seat_general"),
];

/// The complete parsed binding data from a Star Citizen installation.
#[derive(Debug, Clone, Default)]
pub struct ParsedBindings {
    pub action_maps: Vec<ActionMap>,
    pub activation_modes: HashMap<String, ActivationMode>,
}

impl ParsedBindings {
    pub fn map_count(&self) -> usize {
        self.action_maps.len()
    }

    pub fn action_count(&self) -> usize {
        self.action_maps.iter().map(|m| m.actions.len()).sum()
    }

    /// The action `action_name` in the map `map_name`, else where a game update
    /// moved it ([`MOVED_ACTIONS`]), so buttons saved before still work.
    pub fn find(&self, map_name: &str, action_name: &str) -> Option<(&ActionMap, &GameAction)> {
        self.find_exact(map_name, action_name).or_else(|| {
            MOVED_ACTIONS
                .iter()
                .filter(|(from, _)| *from == map_name)
                .find_map(|(_, to)| self.find_exact(to, action_name))
        })
    }

    /// The action `action_name` in the map `map_name` itself.
    pub fn find_exact(
        &self,
        map_name: &str,
        action_name: &str,
    ) -> Option<(&ActionMap, &GameAction)> {
        self.action_maps
            .iter()
            .filter(|m| m.name.as_ref() == map_name)
            .find_map(|m| {
                m.actions
                    .iter()
                    .find(|a| a.name.as_ref() == action_name)
                    .map(|a| (m, a))
            })
    }
}

/// A category of game actions (e.g. "spaceship_general", "on_foot").
#[derive(Debug, Clone)]
pub struct ActionMap {
    /// Internal name (e.g. "spaceship_general").
    pub name: Arc<str>,
    /// Localization key of the label (`UILabel`, else `UICategory`); empty when
    /// the map has neither.
    pub label_key: Arc<str>,
    /// The raw `UICategory` key (e.g. "@ui_CCSpaceFlight"); maps sharing one
    /// can be active at the same time.
    pub ui_category: Arc<str>,
    pub actions: Vec<GameAction>,
}

/// A single bindable game action.
#[derive(Debug, Clone)]
pub struct GameAction {
    /// Internal action name (e.g. "v_power_toggle").
    pub name: Arc<str>,
    /// Localization key of the label (`UILabel`, else `@ui_<name>`).
    pub label_key: Arc<str>,
    /// Bindings for this action across input devices.
    pub bindings: Vec<Binding>,
    /// Reference to the activation mode pool (e.g. "press", "hold").
    pub activation_mode: Option<String>,
    /// Explicit states declared in the XML (e.g. on/off, locked/unlocked).
    /// Present only on toggle-type actions.
    pub states: Vec<ActionState>,
}

impl GameAction {
    /// The binding to simulate: keyboard first, then mouse.
    ///
    /// Keyboard is preferred because EasyAntiCheat blocks synthetic mouse
    /// buttons in relative-mouse mode. `None` for joystick- or gamepad-only
    /// actions, which cannot be simulated.
    pub fn executable_binding(&self) -> Option<&Binding> {
        self.bindings
            .iter()
            .find(|b| b.device == Device::Keyboard)
            .or_else(|| self.bindings.iter().find(|b| b.device == Device::Mouse))
    }
}

/// A named state on a toggle action (parsed from `<states>/<state>` in the XML).
#[derive(Debug, Clone)]
pub struct ActionState {
    /// Internal state name (e.g. "on", "off", "locked", "unlocked").
    pub name: String,
    /// Localization key of the label; empty when the XML has none.
    pub label_key: String,
}

/// A single input binding for an action.
#[derive(Debug, Clone)]
pub struct Binding {
    pub device: Device,
    /// The raw input string (e.g. "keyboard+f", "js1_button3").
    pub input: String,
    /// Modifier keys (e.g. ["lshift", "lctrl"]).
    pub modifiers: Vec<String>,
}

/// Input device type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Mouse,
    Gamepad,
    Joystick,
}

/// Defines how a key triggers an action.
#[derive(Debug, Clone)]
pub struct ActivationMode {
    pub name: String,
    pub on_press: ActivationBehavior,
    pub hold_trigger_delay: Option<f64>,
    /// Parsed from XML; relevant for auto-repeat (not implemented).
    pub hold_repeat_delay: Option<f64>,
}

/// The behavior type of an activation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationBehavior {
    Press,
    Hold,
    Release,
    DoubleTap,
}

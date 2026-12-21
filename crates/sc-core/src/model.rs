//! The parsed keybinding data of one Star Citizen build.
//!
//! Labels are stored as localization keys and resolved at the call site
//! through [`crate::labels`], so a language switch needs no re-parse.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::input::is_axis;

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
    /// The named activation modes, which rebinds of the user refer to.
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
    /// Whether the game ships it as an axis, such as pitch or a zoom level.
    /// The user's bindings do not change it.
    pub axis: bool,
    /// How its key has to be pressed; `None`: a plain press.
    pub activation_mode: Option<ActivationMode>,
}

impl GameAction {
    /// The binding to simulate: keyboard first, then mouse.
    ///
    /// Keyboard is preferred because EasyAntiCheat blocks synthetic mouse
    /// buttons in relative-mouse mode. `None` for actions with nothing to
    /// press: bound to a joystick, a gamepad or an axis only, or not at all.
    pub fn executable_binding(&self) -> Option<&Binding> {
        let on = |device| {
            self.bindings
                .iter()
                .find(|b| b.device == device && !b.is_axis())
        };
        on(Device::Keyboard).or_else(|| on(Device::Mouse))
    }

    /// Whether it is an axis a button cannot do: shipped as one or bound to the
    /// mouse's, and without a key. It is not offered and gets no key generated.
    pub fn is_axis(&self) -> bool {
        let on_mouse =
            |b: &Binding| matches!(b.device, Device::Keyboard | Device::Mouse) && b.is_axis();
        self.executable_binding().is_none() && (self.axis || self.bindings.iter().any(on_mouse))
    }
}

/// A single input binding for an action, read by [`crate::input`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub device: Device,
    /// The key, button or axis alone, in the game's lowercase name: `f`,
    /// `np_1`, `mouse1`, `maxis_x`.
    pub input: String,
    /// Modifier keys (e.g. ["lshift", "lctrl"]).
    pub modifiers: Vec<String>,
    /// How the key has to be pressed, where the binding differs from its
    /// action.
    pub activation_mode: Option<ActivationMode>,
}

impl Binding {
    /// Whether it is an axis, not a key or a button; also one that needs a
    /// button held (`shoulderl+thumbly`).
    pub fn is_axis(&self) -> bool {
        std::iter::once(&self.input)
            .chain(&self.modifiers)
            .any(|key| is_axis(self.device, key))
    }
}

/// Input device type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Mouse,
    Gamepad,
    Joystick,
}

impl Device {
    pub const ALL: [Self; 4] = [Self::Keyboard, Self::Mouse, Self::Gamepad, Self::Joystick];

    /// What the game's files call it, as an attribute and as an element.
    pub fn name(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Mouse => "mouse",
            Self::Gamepad => "gamepad",
            Self::Joystick => "joystick",
        }
    }
}

/// How a key has to be pressed for the game to react. Only what a simulated
/// press must do differently is kept: whether the game acts on the press or
/// the release makes no difference to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivationMode {
    /// How long the key must be down before the action happens; zero for at
    /// once.
    pub press_threshold: Duration,
    /// How often the key must be pressed: 2 for a double tap.
    pub taps: u32,
}

impl Default for ActivationMode {
    /// A plain press.
    fn default() -> Self {
        Self {
            press_threshold: Duration::ZERO,
            taps: 1,
        }
    }
}

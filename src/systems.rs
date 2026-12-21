//! Which game actions switch a ship system whose state the telemetry shows.
//!
//! The table was made by hand from the game's action names. Every value in it
//! was seen to follow the game: on LIVE 4.10 (2026-12-03), master mode and
//! doors on LIVE 5.0 (2026-12-21). G-Safe never changed, so it is not here.

use macrodeck_lib::prelude::*;

use crate::telemetry;

/// What an action does to its system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Toggle,
    On,
    Off,
}

struct System {
    /// The id of the telemetry variable it is read from.
    variable: &'static str,
    /// Takes a while, so it has a state in between.
    moves: bool,
    /// The game switches it off when the player gets up in a landed vehicle.
    stops: bool,
    /// The actions that switch it: `map::action`.
    actions: &'static [(&'static str, Effect)],
}

const fn system(variable: &'static str, actions: &'static [(&'static str, Effect)]) -> System {
    System {
        variable,
        moves: false,
        stops: false,
        actions,
    }
}

impl System {
    const fn moving(self) -> Self {
        Self {
            moves: true,
            ..self
        }
    }

    const fn stopping(self) -> Self {
        Self {
            stops: true,
            ..self
        }
    }
}

const OFF: &str = "off";
const MOVING: &str = "moving";
const ON: &str = "on";
/// The game tells no state right now.
pub const UNAVAILABLE: &str = "unavailable";

#[rustfmt::skip]
const SYSTEMS: &[System] = &[
    system("gear", &[
        ("spaceship_movement::v_toggle_landing_system", Effect::Toggle),
        ("spaceship_movement::v_deploy_landing_system", Effect::On),
        ("spaceship_movement::v_retract_landing_system", Effect::Off),
    ]).moving(),
    system("vtol", &[
        ("spaceship_movement::v_vtol_toggle", Effect::Toggle),
        ("spaceship_movement::v_vtol_on", Effect::On),
        ("spaceship_movement::v_vtol_off", Effect::Off),
    ]).moving(),
    system("lights", &[
        ("lights_controller::v_lights", Effect::Toggle),
        ("lights_controller::v_lights_on", Effect::On),
        ("lights_controller::v_lights_off", Effect::Off),
    ]),
    system("esp", &[
        ("spaceship_movement::v_ifcs_toggle_esp", Effect::Toggle),
    ]),
    system("gimbals-locked", &[
        ("spaceship_weapons::v_weapon_gimbals_state_toggle", Effect::Toggle),
        ("spaceship_weapons::v_weapon_gimbals_state_set_locked", Effect::On),
        ("spaceship_weapons::v_weapon_gimbals_state_set_unlocked", Effect::Off),
    ]),
    // On is SCM. The ship takes 8 s to get into NAV.
    system("mode", &[
        ("spaceship_movement::v_master_mode_cycle_long", Effect::Toggle),
        ("spaceship_movement::v_master_mode_set_scm", Effect::On),
        ("spaceship_movement::v_master_mode_set_nav", Effect::Off),
    ]).moving(),
    system("doors-open", &[
        ("seat_general::v_toggle_all_doors", Effect::Toggle),
        ("seat_general::v_open_all_doors", Effect::On),
        ("seat_general::v_close_all_doors", Effect::Off),
    ]),
    system("power-plants", &[
        ("spaceship_power::v_power_toggle", Effect::Toggle),
        ("spaceship_power::v_power_set_on", Effect::On),
        ("spaceship_power::v_power_set_off", Effect::Off),
    ]),
    system("power-engines", &[
        ("spaceship_power::v_power_toggle_thrusters", Effect::Toggle),
        ("spaceship_power::v_power_set_thrusters_on", Effect::On),
        ("spaceship_power::v_power_set_thrusters_off", Effect::Off),
    ]).stopping(),
    system("power-shields", &[
        ("spaceship_power::v_power_toggle_shields", Effect::Toggle),
        ("spaceship_power::v_power_set_shields_on", Effect::On),
        ("spaceship_power::v_power_set_shields_off", Effect::Off),
    ]),
    system("power-weapons", &[
        ("spaceship_power::v_power_toggle_weapons", Effect::Toggle),
        ("spaceship_power::v_power_set_weapons_on", Effect::On),
        ("spaceship_power::v_power_set_weapons_off", Effect::Off),
    ]),
];

/// The system that the game action `map::action` switches.
fn of(action: &str) -> Option<(&'static System, Effect)> {
    SYSTEMS.iter().find_map(|s| {
        let (_, effect) = s.actions.iter().find(|(a, _)| *a == action)?;
        Some((s, *effect))
    })
}

/// Whether one of the variables `changed` is a system's.
pub fn any_changed(changed: &[&str]) -> bool {
    changed.contains(&"mode-ready") || SYSTEMS.iter().any(|s| changed.contains(&s.variable))
}

/// Where a system stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Off,
    /// Between the two, e.g. gear coming out.
    Deploying,
    Retracting,
    On,
}

impl Position {
    /// The same, for who calls on what is off here.
    pub fn inverted(self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::Deploying => Self::Retracting,
            Self::Retracting => Self::Deploying,
            Self::On => Self::Off,
        }
    }
}

fn position(value: &VariableValue) -> Option<Position> {
    match value {
        VariableValue::Boolean(true) => Some(Position::On),
        VariableValue::Boolean(false) => Some(Position::Off),
        VariableValue::Text(text) => match text.as_str() {
            "deployed" => Some(Position::On),
            "retracted" => Some(Position::Off),
            "deploying" => Some(Position::Deploying),
            "retracting" => Some(Position::Retracting),
            "SCM" => Some(Position::On),
            "NAV" => Some(Position::Off),
            _ => None,
        },
        _ => None,
    }
}

/// Where the system of the game action `map::action` stands, if known.
pub fn position_of(cx: &Context, action: &str) -> Option<Position> {
    let variable = of(action)?.0.variable;
    let position = position(&telemetry::value(cx, variable))?;
    Some(if variable == "mode" {
        spooled(position, &telemetry::value(cx, "mode-ready"))
    } else {
        position
    })
}

/// The master mode with its spool. Into SCM it takes 0.2 s, which would only
/// flicker.
fn spooled(mode: Position, ready: &VariableValue) -> Position {
    match (mode, ready) {
        (Position::Off, VariableValue::Boolean(false)) => Position::Retracting,
        _ => mode,
    }
}

/// Whether the telemetry cannot say where the system of `map::action` stands
/// right now, though it shows a state: a press then sends the system's toggle
/// action, which is right either way. Only the ship's power has such a state.
pub fn is_unclear(cx: &Context, action: &str) -> bool {
    of(action).is_some_and(|(system, _)| system.variable == "power-plants")
        && telemetry::ship_power_unclear(cx)
}

/// Whether `map::action` only switches its system off.
pub fn switches_off(action: &str) -> bool {
    of(action).is_some_and(|(_, effect)| effect == Effect::Off)
}

/// Whether the telemetry shows the system of `map::action`.
pub fn is_shown(action: &str) -> bool {
    of(action).is_some()
}

/// Whether the system of `map::action` takes a while from one state to the other.
pub fn moves(action: &str) -> bool {
    of(action).is_some_and(|(system, _)| system.moves)
}

/// Whether the system of `map::action` stops when the player gets up.
pub fn stops(action: &str) -> bool {
    of(action).is_some_and(|(system, _)| system.stops)
}

/// A state whose name is not written on the button: the face shows it.
pub fn state_def(id: &str, name: &str) -> StateDef {
    StateDef::new(id, name).button_label("")
}

pub fn state_id(position: Position) -> &'static str {
    match position {
        Position::Off => OFF,
        Position::Deploying | Position::Retracting => MOVING,
        Position::On => ON,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_action_is_listed_once_and_every_variable_exists() {
        let mut seen = HashSet::new();
        let ids: HashSet<String> = telemetry::definitions()
            .map(|d| d.name().to_string())
            .collect();
        for system in SYSTEMS {
            let name = format!("sc_{}", system.variable.replace('-', "_"));
            assert!(ids.contains(&name), "{name}");
            for (action, _) in system.actions {
                assert!(seen.insert(action), "{action} twice");
            }
        }
    }

    /// Skips itself without the game.
    #[test]
    fn the_installed_build_has_the_actions() {
        let Ok(installs) = sc_core::sc_discovery::discover() else {
            return;
        };
        let Some(loaded) = installs.first().and_then(|i| sc_core::load(i).ok()) else {
            return;
        };
        for (action, _) in SYSTEMS.iter().flat_map(|s| s.actions) {
            assert!(crate::binding::find(&loaded, action).is_some(), "{action}");
        }
    }

    #[test]
    fn values_become_positions() {
        use VariableValue::{Boolean, Unavailable};
        assert_eq!(position(&Boolean(true)), Some(Position::On));
        assert_eq!(position(&"deployed".into()), Some(Position::On));
        assert_eq!(position(&"retracted".into()), Some(Position::Off));
        assert_eq!(position(&"retracting".into()), Some(Position::Retracting));
        assert_eq!(position(&"SCM".into()), Some(Position::On));
        assert_eq!(position(&"NAV".into()), Some(Position::Off));
        let (ready, not) = (Boolean(true), Boolean(false));
        assert_eq!(spooled(Position::Off, &not), Position::Retracting);
        assert_eq!(spooled(Position::Off, &ready), Position::Off);
        assert_eq!(spooled(Position::On, &not), Position::On);
        assert_eq!(position(&Unavailable), None);
    }
}

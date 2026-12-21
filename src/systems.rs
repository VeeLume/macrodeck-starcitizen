//! Which toggle groups are ship systems whose state the telemetry shows, and
//! where those stand.
//!
//! The table was made by hand. Every value in it was seen to follow the game:
//! on LIVE 4.10 (2026-12-03), master mode and doors on LIVE 5.0 (2026-12-21).
//! G-Safe never changed, so it is not here.

use macrodeck_lib::prelude::*;
use sc_core::toggles::ToggleGroup;

use crate::telemetry;

pub struct System {
    /// The id of the toggle group that switches it.
    group: &'static str,
    /// The id of the telemetry variable it is read from.
    variable: &'static str,
    /// Takes a while, so it has a state in between.
    pub moves: bool,
    /// The game switches it off when the player gets up in a landed vehicle.
    pub stops: bool,
    /// The variable is on where the group is off.
    inverted: bool,
}

const fn system(group: &'static str, variable: &'static str) -> System {
    System {
        group,
        variable,
        moves: false,
        stops: false,
        inverted: false,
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

    const fn inverted(self) -> Self {
        Self {
            inverted: true,
            ..self
        }
    }

    /// Where it stands, if the telemetry tells.
    pub fn position(&self, cx: &Context) -> Option<Position> {
        let position = position(&telemetry::value(cx, self.variable))?;
        Some(if self.inverted {
            position.inverted()
        } else if self.variable == "mode" {
            spooled(position, &telemetry::value(cx, "mode-ready"))
        } else {
            position
        })
    }

    /// Whether the telemetry cannot say where it stands right now, though it
    /// shows a state: a press then sends the group's toggle action, which is
    /// right either way. Only the ship's power has such a state.
    pub fn is_unclear(&self, cx: &Context) -> bool {
        self.variable == "power-plants" && telemetry::ship_power_unclear(cx)
    }
}

const OFF: &str = "off";
const MOVING: &str = "moving";
const ON: &str = "on";
/// The game tells no state right now.
pub const UNAVAILABLE: &str = "unavailable";

const SYSTEMS: &[System] = &[
    system("spaceship_movement.landing_system", "gear").moving(),
    system("spaceship_movement.vtol", "vtol").moving(),
    system("lights_controller.headlights", "lights"),
    system("spaceship_movement.esp", "esp"),
    // On is unlocked.
    system("spaceship_weapons.gimbal_lock", "gimbals-locked").inverted(),
    // On is SCM. The ship takes 8 s to get into NAV.
    system("spaceship_movement.master_mode", "mode").moving(),
    system("spaceship_general.all_doors", "doors-open"),
    system("spaceship_power.all", "power-plants"),
    system("spaceship_power.thrusters", "power-engines").stopping(),
    system("spaceship_power.shields", "power-shields"),
    system("spaceship_power.weapons", "power-weapons"),
];

/// The system that `group` switches, if the telemetry shows it.
pub fn of(group: &ToggleGroup) -> Option<&'static System> {
    SYSTEMS.iter().find(|s| s.group == group.id)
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
    fn inverted(self) -> Self {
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

/// The master mode with its spool. Into SCM it takes 0.2 s, which would only
/// flicker.
fn spooled(mode: Position, ready: &VariableValue) -> Position {
    match (mode, ready) {
        (Position::Off, VariableValue::Boolean(false)) => Position::Retracting,
        _ => mode,
    }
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
    use sc_core::toggles;
    use std::collections::HashSet;

    #[test]
    fn every_group_and_variable_exists_and_is_used_once() {
        let ids: HashSet<String> = telemetry::definitions()
            .map(|d| d.name().to_string())
            .collect();
        let (mut groups, mut variables) = (HashSet::new(), HashSet::new());
        for system in SYSTEMS {
            let name = format!("sc_{}", system.variable.replace('-', "_"));
            assert!(ids.contains(&name), "{name}");
            assert!(variables.insert(name), "{} twice", system.variable);
            assert!(toggles::find(system.group).is_some(), "{}", system.group);
            assert!(groups.insert(system.group), "{} twice", system.group);
        }
    }

    #[test]
    fn only_the_gimbals_are_the_other_way_round() {
        let inverted: Vec<&str> = SYSTEMS
            .iter()
            .filter(|s| s.inverted)
            .map(|s| s.group)
            .collect();
        assert_eq!(inverted, ["spaceship_weapons.gimbal_lock"]);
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
        for group in toggles::groups().iter().filter(|g| of(g).is_some()) {
            for action in group.actions() {
                let found = loaded.bindings.find(&group.map, action);
                assert!(found.is_some(), "{action}");
            }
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

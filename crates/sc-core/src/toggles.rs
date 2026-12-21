//! Systems that can be switched on and off: which game actions do it and what
//! the two states are called. Curated in `assets/toggle-groups.toml`.

use std::sync::LazyLock;

use serde::Deserialize;

use crate::model::{GameAction, ParsedBindings};

#[derive(Debug, Clone, Deserialize)]
pub struct ToggleGroup {
    /// Stable: saved buttons keep it.
    pub id: String,
    pub name: String,
    /// The action map of the actions.
    pub map: String,
    pub toggle: Option<String>,
    pub on: Option<String>,
    pub off: Option<String>,
    #[serde(default)]
    pub label_on: String,
    #[serde(default)]
    pub label_off: String,
    /// How the game starts, where nothing tells.
    #[serde(default)]
    pub start_on: bool,
    /// The set it belongs to: only one of its groups is on at a time.
    pub one_of: Option<String>,
}

#[derive(Deserialize)]
struct File {
    group: Vec<ToggleGroup>,
}

static GROUPS: LazyLock<Vec<ToggleGroup>> = LazyLock::new(|| {
    toml::from_str::<File>(include_str!("../assets/toggle-groups.toml"))
        .expect("the bundled toggle groups parse")
        .group
});

/// All groups, in the order of the game's keybinding settings.
pub fn groups() -> &'static [ToggleGroup] {
    &GROUPS
}

pub fn find(id: &str) -> Option<&'static ToggleGroup> {
    groups().iter().find(|g| g.id == id)
}

impl ToggleGroup {
    /// Its actions: toggle, on, off, as far as it has them.
    pub fn actions(&self) -> impl Iterator<Item = &str> {
        [&self.toggle, &self.on, &self.off]
            .into_iter()
            .filter_map(|a| a.as_deref())
    }

    /// The groups that are off while this one is on.
    pub fn alternatives(&self) -> impl Iterator<Item = &'static ToggleGroup> {
        groups()
            .iter()
            .filter(|g| self.one_of.is_some() && g.one_of == self.one_of && g.id != self.id)
    }

    /// The action that brings it to `on`: the one for that state, else the
    /// toggle. One with a key is preferred.
    pub fn action_for<'a>(&'a self, on: bool, bindings: &'a ParsedBindings) -> Option<&'a str> {
        let direct = if on { &self.on } else { &self.off };
        let mut present = [direct, &self.toggle]
            .into_iter()
            .filter_map(|a| a.as_deref())
            .filter_map(|name| Some((name, self.find(name, bindings)?)));
        let first = present.next()?;
        if first.1.executable_binding().is_some() {
            return Some(first.0);
        }
        let bound = present.find(|(_, a)| a.executable_binding().is_some());
        Some(bound.unwrap_or(first).0)
    }

    /// Its toggle action, when that has a key: right whichever state it is in.
    pub fn toggle_with_key(&self, bindings: &ParsedBindings) -> Option<&str> {
        let toggle = self.toggle.as_deref()?;
        self.find(toggle, bindings)?.executable_binding()?;
        Some(toggle)
    }

    fn find<'a>(&self, name: &str, bindings: &'a ParsedBindings) -> Option<&'a GameAction> {
        bindings.find(&self.map, name).map(|(_, a)| a)
    }

    /// Whether this build has it in its own map. One whose actions a game
    /// update moved ([`crate::model::MOVED_ACTIONS`]) still fires for buttons
    /// saved with it, but is not offered: the group of the new map is.
    pub fn exists(&self, bindings: &ParsedBindings) -> bool {
        self.actions()
            .any(|a| bindings.find_exact(&self.map, a).is_some())
    }

    /// What its states are called: off and on.
    pub fn state_names(&self) -> (&str, &str) {
        if self.label_on == self.label_off {
            ("Off", "On")
        } else {
            (&self.label_off, &self.label_on)
        }
    }

    /// The text on a button.
    pub fn label(&self, on: bool) -> &str {
        let label = if on { &self.label_on } else { &self.label_off };
        if label.is_empty() { &self.name } else { label }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_default_profile;
    use std::collections::HashSet;

    #[test]
    fn the_bundled_groups_are_usable() {
        let mut ids = HashSet::new();
        for group in groups() {
            assert!(ids.insert(&group.id), "{} twice", group.id);
            // Both directions must be possible.
            assert!(
                group.toggle.is_some() || (group.on.is_some() && group.off.is_some()),
                "{}",
                group.id
            );
        }
    }

    #[test]
    fn the_ship_modes_are_alternatives() {
        let modes: Vec<&str> = groups()
            .iter()
            .filter(|g| g.alternatives().next().is_some())
            .map(|g| g.id.as_str())
            .collect();
        assert_eq!(
            modes,
            [
                "seat_general.mining_mode",
                "seat_general.salvage_mode",
                "seat_general.scan_mode",
                "seat_general.quantum_mode",
                "seat_general.missile_mode",
                "seat_general.guns_mode",
                "seat_general.flight_mode",
            ]
        );
        let guns = find("seat_general.guns_mode").unwrap();
        assert_eq!(guns.alternatives().count(), modes.len() - 1);
        assert!(guns.alternatives().all(|g| g.id != guns.id));
    }

    /// 5.0: the door actions live in seat_general only.
    #[test]
    fn moved_door_actions_fire_for_old_groups_but_only_the_new_is_offered() {
        let five = parse_default_profile(
            r#"<profile><actionmap name="seat_general">
            <action name="v_toggle_all_doors" keyboard="o"/>
            </actionmap><actionmap name="vehicle_general">
            <action name="v_horn" keyboard="h"/>
            </actionmap></profile>"#,
        )
        .unwrap();
        let ship = find("spaceship_general.all_doors").unwrap();
        let vehicle = find("vehicle_general.all_doors").unwrap();
        for group in [ship, vehicle] {
            assert_eq!(group.action_for(true, &five), Some("v_toggle_all_doors"));
        }
        assert!(ship.exists(&five) && !vehicle.exists(&five));
    }

    fn bindings(toggle: &str, on: &str) -> ParsedBindings {
        let xml = format!(
            r#"<profile><actionmap name="spaceship_movement">
            <action name="v_toggle_landing_system" keyboard="{toggle}"/>
            <action name="v_deploy_landing_system" keyboard="{on}"/>
            </actionmap></profile>"#
        );
        parse_default_profile(&xml).unwrap()
    }

    #[test]
    fn the_direct_action_wins_unless_only_the_toggle_has_a_key() {
        let gear = find("spaceship_movement.landing_system").unwrap();
        let both = bindings("n", "m");
        assert_eq!(
            gear.action_for(true, &both),
            Some("v_deploy_landing_system")
        );
        // This build has no retract action.
        assert_eq!(
            gear.action_for(false, &both),
            Some("v_toggle_landing_system")
        );
        let toggle_only = bindings("n", " ");
        assert_eq!(
            gear.action_for(true, &toggle_only),
            Some("v_toggle_landing_system")
        );
        // No key at all: the direct one, so the error names it.
        let none = bindings(" ", " ");
        assert_eq!(
            gear.action_for(true, &none),
            Some("v_deploy_landing_system")
        );
        let other = parse_default_profile("<profile></profile>").unwrap();
        assert_eq!(gear.action_for(true, &other), None);
        assert!(gear.exists(&both) && !gear.exists(&other));
    }
}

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
    #[serde(default)]
    pub description: String,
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

    fn find<'a>(&self, name: &str, bindings: &'a ParsedBindings) -> Option<&'a GameAction> {
        bindings.find(&self.map, name).map(|(_, a)| a)
    }

    /// Whether this build has it.
    pub fn exists(&self, bindings: &ParsedBindings) -> bool {
        self.actions().any(|a| self.find(a, bindings).is_some())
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

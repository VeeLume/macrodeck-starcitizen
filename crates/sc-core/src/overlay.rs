use std::collections::HashMap;

use anyhow::{Context, Result};
use tracing::{debug, warn};

use crate::input::{DeviceInput, parse_keys, split_device};
use crate::model::*;
use crate::parser::parse_taps;

/// What the user changed about one action, from actionmaps.xml.
#[derive(Debug, Clone)]
pub struct UserOverride {
    pub action_map: String,
    pub action_name: String,
    /// The `<rebind>` elements as written, so that a generated profile can
    /// hand them back unchanged.
    pub rebinds: Vec<Rebind>,
}

impl UserOverride {
    /// Whether the user took the binding of `device` away.
    pub fn clears(&self, device: Device) -> bool {
        self.rebinds
            .iter()
            .any(|r| r.device() == Some(device) && r.binding().is_none())
    }
}

/// The attributes of one `<rebind>`, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebind(pub Vec<(String, String)>);

impl Rebind {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }

    /// The `input` attribute taken apart; `None` for a device the plugin does
    /// not know.
    pub fn input(&self) -> Option<DeviceInput<'_>> {
        split_device(self.attribute("input")?)
    }

    pub fn device(&self) -> Option<Device> {
        self.input().map(|i| i.device)
    }

    /// What it binds; `None` where it clears the device's binding (the game
    /// writes `kb1_ ` with a space for the key).
    pub fn binding(&self) -> Option<Binding> {
        let input = self.input()?;
        parse_keys(input.device, input.keys)
    }

    /// `usual`, changed by the rebind's own `activationMode` and `multiTap`.
    fn activation_mode(
        &self,
        usual: Option<ActivationMode>,
        modes: &HashMap<String, ActivationMode>,
    ) -> Option<ActivationMode> {
        let named = self.attribute("activationMode").and_then(|name| {
            let mode = modes.get(name).copied();
            if mode.is_none() {
                warn!(mode = name, "unknown activation mode in a rebind");
            }
            mode
        });
        let mode = named.or(usual);
        match parse_taps(self.attribute("multiTap")) {
            Some(taps) => Some(ActivationMode {
                taps,
                ..mode.unwrap_or_default()
            }),
            None => mode,
        }
    }
}

/// Parse the user's actionmaps.xml overlay file.
///
/// Handles the real SC format: `<ActionMaps> > <ActionProfiles> > <actionmap>`
/// as well as the simpler `<ActionMaps> > <actionmap>` used in tests/generators.
pub fn parse_user_overlay(xml: &str) -> Result<Vec<UserOverride>> {
    let doc = roxmltree::Document::parse(xml).context("Failed to parse actionmaps.xml")?;
    let root = doc.root_element();

    let mut overrides = Vec::new();

    // Descend through wrapper elements to find the node containing <actionmap> children.
    // Real SC format: <ActionMaps> > <ActionProfiles> > <actionmap>
    // Generator format: <ActionMaps> > <actionmap>
    let maps_root = root
        .children()
        .find(|n| n.has_tag_name("ActionMaps"))
        .unwrap_or(root);

    // Check for <ActionProfiles> wrapper (present in real SC files)
    let maps_root = maps_root
        .children()
        .find(|n| n.has_tag_name("ActionProfiles"))
        .unwrap_or(maps_root);

    for map_node in maps_root.children().filter(|n| n.has_tag_name("actionmap")) {
        let map_name = match map_node.attribute("name") {
            Some(n) => n.to_string(),
            None => continue,
        };

        for action_node in map_node.children().filter(|n| n.has_tag_name("action")) {
            let action_name = match action_node.attribute("name") {
                Some(n) => n.to_string(),
                None => continue,
            };

            let rebinds: Vec<Rebind> = action_node
                .children()
                .filter(|n| n.has_tag_name("rebind") && n.has_attribute("input"))
                .map(|rebind| {
                    Rebind(
                        rebind
                            .attributes()
                            .map(|a| (a.name().to_string(), a.value().to_string()))
                            .collect(),
                    )
                })
                .collect();

            if !rebinds.is_empty() {
                overrides.push(UserOverride {
                    action_map: map_name.clone(),
                    action_name,
                    rebinds,
                });
            }
        }
    }

    debug!("Parsed {} user override entries", overrides.len());
    Ok(overrides)
}

/// Apply user overrides on top of the default bindings.
///
/// For each override, find the matching action map and action, then:
/// - Remove bindings for devices the user explicitly cleared
/// - Replace bindings for devices that have a new binding
pub fn apply_overlay(bindings: &mut ParsedBindings, overrides: &[UserOverride]) {
    let modes = &bindings.activation_modes;
    for ovr in overrides {
        let actions = bindings
            .action_maps
            .iter_mut()
            .filter(|m| m.name.as_ref() == ovr.action_map)
            .flat_map(|m| &mut m.actions)
            .filter(|a| a.name.as_ref() == ovr.action_name);
        for action in actions {
            action.bindings.retain(|b| !ovr.clears(b.device));
            for rebind in &ovr.rebinds {
                let Some(new) = rebind.binding() else {
                    continue;
                };
                let existing = action.bindings.iter_mut().find(|b| b.device == new.device);
                // The mode of the binding it replaces goes on, unless the
                // rebind names one.
                let usual = existing
                    .as_ref()
                    .and_then(|b| b.activation_mode)
                    .or(action.activation_mode);
                let new = Binding {
                    activation_mode: rebind.activation_mode(usual, modes),
                    ..new
                };
                match existing {
                    Some(existing) => *existing = new,
                    None => action.bindings.push(new),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_default_profile;

    /// What an override binds, as `(device, key, modifiers)`.
    fn bound(ovr: &UserOverride) -> Vec<(Device, String, Vec<String>)> {
        ovr.rebinds
            .iter()
            .filter_map(Rebind::binding)
            .map(|b| (b.device, b.input, b.modifiers))
            .collect()
    }

    fn key(device: Device, key: &str, modifiers: &[&str]) -> (Device, String, Vec<String>) {
        let modifiers = modifiers.iter().map(|m| m.to_string()).collect();
        (device, key.to_string(), modifiers)
    }

    #[test]
    fn parse_simple_overlay_xml() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<ActionMaps>
  <actionmap name="spaceship_general">
    <action name="v_power_toggle">
      <rebind input="kb1_g"/>
    </action>
  </actionmap>
</ActionMaps>"#;

        let overrides = parse_user_overlay(xml).unwrap();
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0].action_map, "spaceship_general");
        assert_eq!(overrides[0].action_name, "v_power_toggle");
        assert_eq!(bound(&overrides[0]), [key(Device::Keyboard, "g", &[])]);
    }

    #[test]
    fn parse_real_sc_overlay_with_action_profiles_wrapper() {
        // Real SC format: <ActionMaps> > <ActionProfiles> > <actionmap>
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<ActionMaps>
 <ActionProfiles version="1" optionsVersion="2" rebindVersion="2" profileName="default">
  <deviceoptions name="Mouse">
   <option input="@pause_OptionsMouseSmoothing" saturation="0"/>
  </deviceoptions>
  <options type="keyboard" instance="1" Product="Tastatur"/>
  <modifiers />
  <actionmap name="seat_general">
   <action name="v_enter_remote_turret_1">
    <rebind input="kb1_ralt+rctrl+f2"/>
   </action>
   <action name="v_set_flight_mode">
    <rebind input="kb1_ralt+f2"/>
   </action>
  </actionmap>
  <actionmap name="spaceship_general">
   <action name="v_close_all_doors">
    <rebind input="kb1_lalt+f4"/>
   </action>
  </actionmap>
 </ActionProfiles>
</ActionMaps>"#;

        let overrides = parse_user_overlay(xml).unwrap();
        assert_eq!(overrides.len(), 3);

        // First action: kb1_ralt+rctrl+f2 → modifiers [ralt, rctrl], key f2
        let turret = &overrides[0];
        assert_eq!(turret.action_map, "seat_general");
        assert_eq!(turret.action_name, "v_enter_remote_turret_1");
        assert_eq!(
            bound(turret),
            [key(Device::Keyboard, "f2", &["ralt", "rctrl"])]
        );

        // Second action: kb1_ralt+f2 → modifier [ralt], key f2
        let flight = &overrides[1];
        assert_eq!(flight.action_name, "v_set_flight_mode");
        assert_eq!(bound(flight), [key(Device::Keyboard, "f2", &["ralt"])]);

        // Third action: kb1_lalt+f4 → modifier [lalt], key f4
        let doors = &overrides[2];
        assert_eq!(doors.action_map, "spaceship_general");
        assert_eq!(bound(doors), [key(Device::Keyboard, "f4", &["lalt"])]);
    }

    /// The excerpt of the game's defaults with `rebind` made by the user for
    /// `action` in `map`: the action then.
    fn rebound(map: &str, action: &str, rebind: &str) -> GameAction {
        let defaults = include_str!("../tests/fixtures/defaultProfile-excerpt.xml");
        let mut bindings = parse_default_profile(defaults).unwrap();
        let xml = format!(
            r#"<ActionMaps><actionmap name="{map}"><action name="{action}">{rebind}</action></actionmap></ActionMaps>"#
        );
        apply_overlay(&mut bindings, &parse_user_overlay(&xml).unwrap());
        bindings.find_exact(map, action).unwrap().1.clone()
    }

    #[test]
    fn a_rebind_replaces_the_binding() {
        let action = rebound(
            "spaceship_power",
            "v_power_toggle",
            r#"<rebind input="kb1_ralt+g"/>"#,
        );
        assert_eq!(action.bindings.len(), 1);
        assert_eq!(action.bindings[0].input, "g");
        assert_eq!(action.bindings[0].modifiers, ["ralt"]);
    }

    #[test]
    fn a_rebind_can_change_the_activation_mode() {
        let mode = |map, action, rebind| {
            let action = rebound(map, action, rebind);
            let mode = action.executable_binding().unwrap().activation_mode;
            let mode = mode.unwrap();
            (mode.press_threshold.as_millis(), mode.taps)
        };
        let cycle = |rebind| mode("spaceship_movement", "v_master_mode_cycle_long", rebind);
        assert_eq!(cycle(r#"<rebind input="kb1_g"/>"#), (250, 1), "stays");
        assert_eq!(
            cycle(r#"<rebind input="kb1_g" activationMode="press"/>"#),
            (0, 1)
        );
        assert_eq!(
            cycle(r#"<rebind input="kb1_g" activationMode="delayed_press_long"/>"#),
            (1500, 1)
        );
        assert_eq!(
            cycle(r#"<rebind input="kb1_g" activationMode="press" multiTap="2"/>"#),
            (0, 2)
        );
        assert_eq!(
            cycle(r#"<rebind input="kb1_g" activationMode="not_there"/>"#),
            (250, 1)
        );
        let throttle = |rebind| mode("spaceship_power", "v_power_throttle_min", rebind);
        assert_eq!(throttle(r#"<rebind input="kb1_g" multiTap="1"/>"#), (0, 1));
        // The mode of the keyboard element it replaces.
        let roll = mode("prone", "prone_rollleft", r#"<rebind input="kb1_g"/>"#);
        assert_eq!(roll, (0, 2));
    }

    #[test]
    fn an_axis_with_a_key_of_the_user_is_pressed_with_it() {
        let look = rebound(
            "spaceship_movement",
            "v_pitch_mouse",
            r#"<rebind input="kb1_f1"/>"#,
        );
        assert!(!look.is_axis());
        assert_eq!(look.executable_binding().unwrap().input, "f1");
    }

    #[test]
    fn a_cleared_binding_is_gone() {
        let power = rebound(
            "spaceship_power",
            "v_power_toggle",
            r#"<rebind input="kb1_ "/>"#,
        );
        assert!(power.bindings.is_empty());
    }

    /// Kept for the generated profile, but nothing the plugin can use.
    #[test]
    fn a_rebind_of_an_unknown_device_changes_nothing() {
        let xml = r#"<ActionMaps><actionmap name="m"><action name="a">
            <rebind input="xx1_f"/></action></actionmap></ActionMaps>"#;
        let overrides = parse_user_overlay(xml).unwrap();
        assert_eq!(overrides[0].rebinds.len(), 1);
        assert!(bound(&overrides[0]).is_empty());
        assert!(Device::ALL.iter().all(|&d| !overrides[0].clears(d)));
    }

    #[test]
    fn parse_clear_binding_from_actionmaps_xml() {
        // Real SC format when user clears a default binding
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<ActionMaps>
 <ActionProfiles version="1" optionsVersion="2" rebindVersion="2" profileName="default">
  <modifiers />
  <actionmap name="seat_general">
   <action name="v_emergency_exit">
    <rebind input="kb1_ "/>
   </action>
  </actionmap>
 </ActionProfiles>
</ActionMaps>"#;

        let overrides = parse_user_overlay(xml).unwrap();
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0].action_name, "v_emergency_exit");
        assert!(
            bound(&overrides[0]).is_empty(),
            "cleared binding should not produce a Binding"
        );
        assert!(overrides[0].clears(Device::Keyboard));
        assert!(!overrides[0].clears(Device::Mouse));
    }

    /// Parse the real multi-override example file and verify all override types
    /// are handled: keyboard rebind, mouse rebind, keyboard clear, mouse clear.
    #[test]
    fn parse_multiple_rebinds_example_file() {
        let xml = include_str!("../tests/fixtures/actionmaps-multiple-rebinds.xml");
        let overrides = parse_user_overlay(xml).unwrap();

        // 4 actions across 2 action maps
        assert_eq!(
            overrides.len(),
            4,
            "expected 4 overrides, got {}",
            overrides.len()
        );

        // v_emergency_exit: keyboard clear
        let exit = overrides
            .iter()
            .find(|o| o.action_name == "v_emergency_exit")
            .unwrap();
        assert_eq!(exit.action_map, "seat_general");
        assert!(bound(exit).is_empty());
        assert!(exit.clears(Device::Keyboard));

        // v_ads_hold: keyboard rebind to S
        let ads = overrides
            .iter()
            .find(|o| o.action_name == "v_ads_hold")
            .unwrap();
        assert_eq!(ads.action_map, "spaceship_view");
        assert_eq!(bound(ads), [key(Device::Keyboard, "s", &[])]);
        assert!(!ads.clears(Device::Keyboard));

        // v_view_dynamic_zoom_rel: mouse rebind to maxis_y
        let zoom = overrides
            .iter()
            .find(|o| o.action_name == "v_view_dynamic_zoom_rel")
            .unwrap();
        assert_eq!(zoom.action_map, "spaceship_view");
        assert_eq!(bound(zoom), [key(Device::Mouse, "maxis_y", &[])]);
        assert!(!zoom.clears(Device::Mouse));

        // v_view_pitch_mouse: mouse clear
        let pitch = overrides
            .iter()
            .find(|o| o.action_name == "v_view_pitch_mouse")
            .unwrap();
        assert_eq!(pitch.action_map, "spaceship_view");
        assert!(bound(pitch).is_empty());
        assert!(pitch.clears(Device::Mouse));
    }
}

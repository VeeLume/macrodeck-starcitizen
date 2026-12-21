use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use tracing::debug;

use crate::input::parse_keys;
use crate::model::*;

/// Parse the defaultProfile.xml text into the binding data model.
///
/// Labels are kept as localization keys (holotable's rule): resolve them with
/// [`crate::labels`] against whichever `LocaleMap` is current.
pub fn parse_default_profile(xml: &str) -> Result<ParsedBindings> {
    let doc = roxmltree::Document::parse(xml).context("Failed to parse defaultProfile.xml")?;

    let root = doc.root_element();
    let mut activation_modes = HashMap::new();
    let mut action_maps = Vec::new();

    // Parse activation modes (under <ActivationModes><ActivationMode .../>)
    if let Some(modes_node) = root.children().find(|n| n.has_tag_name("ActivationModes")) {
        for mode_node in modes_node
            .children()
            .filter(|n| n.has_tag_name("ActivationMode"))
        {
            if let Some(name) = mode_node.attribute("name") {
                activation_modes.insert(name.to_string(), parse_activation_mode(&mode_node));
            }
        }
    }
    debug!("Parsed {} activation modes", activation_modes.len());

    // Parse action maps (under <actionmap name="...">)
    for map_node in root.children().filter(|n| n.has_tag_name("actionmap")) {
        if let Some(map) = parse_action_map(&map_node, &activation_modes) {
            action_maps.push(map);
        }
    }

    debug!(
        "Parsed {} action maps with {} total actions",
        action_maps.len(),
        action_maps.iter().map(|m| m.actions.len()).sum::<usize>()
    );

    Ok(ParsedBindings {
        action_maps,
        activation_modes,
    })
}

/// The attribute `name` in any capitalisation, as the game reads it: some
/// actions have `ActivationMode` for `activationMode`.
fn attribute<'a>(node: &roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name().eq_ignore_ascii_case(name))
        .map(|a| a.value())
}

/// What an `<ActivationMode>`, or an action with the same attributes, asks of
/// a press.
fn parse_activation_mode(node: &roxmltree::Node) -> ActivationMode {
    // -1 stands for no threshold.
    let seconds = |name| {
        attribute(node, name)
            .and_then(|v| v.parse().ok())
            .and_then(|v| Duration::try_from_secs_f64(v).ok())
            .filter(|d| !d.is_zero())
    };
    let is_on = |name| attribute(node, name) == Some("1");
    // An action that acts only while held starts after the hold delay.
    let held = is_on("onHold") && !is_on("onPress");
    ActivationMode {
        press_threshold: seconds("pressTriggerThreshold")
            .or_else(|| seconds("holdTriggerDelay").filter(|_| held))
            .unwrap_or_default(),
        taps: parse_taps(attribute(node, "multiTap")).unwrap_or(1),
    }
}

/// A `multiTap` value.
pub(crate) fn parse_taps(value: Option<&str>) -> Option<u32> {
    value?.parse().ok().filter(|taps| *taps > 0)
}

/// The mode `node` names, if any.
fn named_mode(
    node: &roxmltree::Node,
    modes: &HashMap<String, ActivationMode>,
) -> Option<ActivationMode> {
    modes.get(attribute(node, "activationMode")?).copied()
}

fn parse_action_map(
    node: &roxmltree::Node,
    modes: &HashMap<String, ActivationMode>,
) -> Option<ActionMap> {
    let name = node.attribute("name")?;
    let name: Arc<str> = Arc::from(name);

    // UICategory groups maps that can be active simultaneously
    let ui_category_key = node.attribute("UICategory").unwrap_or("");
    let ui_category: Arc<str> = Arc::from(ui_category_key);

    // UILabel is the display label for this map; fall back to UICategory
    // (empty: the label is the humanized map name).
    let ui_label_key = node.attribute("UILabel").unwrap_or("");
    let label_key: Arc<str> = if !ui_label_key.is_empty() {
        Arc::from(ui_label_key)
    } else {
        ui_category.clone()
    };

    let mut actions = Vec::new();
    for action_node in node.children().filter(|n| n.has_tag_name("action")) {
        if let Some(action) = parse_game_action(&action_node, modes) {
            actions.push(action);
        }
    }

    Some(ActionMap {
        name,
        label_key,
        ui_category,
        actions,
    })
}

fn parse_game_action(
    node: &roxmltree::Node,
    modes: &HashMap<String, ActivationMode>,
) -> Option<GameAction> {
    let name = node.attribute("name")?;
    let name: Arc<str> = Arc::from(name);

    // The UILabel attribute, else the key named after the action itself.
    let ui_label_key = node.attribute("UILabel").unwrap_or("");
    let label_key: Arc<str> = if !ui_label_key.is_empty() {
        Arc::from(ui_label_key)
    } else {
        Arc::from(format!("@ui_{name}"))
    };

    // The mode it names, else the one its own attributes describe.
    let activation_mode = named_mode(node, modes).unwrap_or_else(|| parse_activation_mode(node));

    let mut bindings = Vec::new();

    // 1. Device attributes, e.g. keyboard="ralt+y", gamepad="shoulderl+a"
    for device in Device::ALL {
        if let Some(value) = node.attribute(device.name()) {
            bindings.extend(parse_keys(device, value));
        }
    }

    // 2. Device elements, e.g. <keyboard activationMode="double_tap" input="q"/>,
    //    or with several inputs: <keyboard><inputdata input="enter"/></keyboard>
    for device in Device::ALL {
        for element in node.children().filter(|n| n.has_tag_name(device.name())) {
            let inputs = element.children().filter(|n| n.has_tag_name("inputdata"));
            for input in std::iter::once(element).chain(inputs) {
                if let Some(value) = input.attribute("input")
                    && let Some(binding) = parse_keys(device, value)
                {
                    bindings.push(Binding {
                        activation_mode: named_mode(&element, modes),
                        ..binding
                    });
                }
            }
        }
    }

    // Only an axis has `optionGroup` (its curve and direction) without a
    // binding of any device, next to the four directions of a view.
    let tuned = || {
        node.has_attribute("optionGroup")
            && !["_left", "_right", "_up", "_down"]
                .iter()
                .any(|direction| name.ends_with(direction))
    };
    let axis = if bindings.is_empty() {
        tuned()
    } else {
        bindings.iter().all(Binding::is_axis)
    };

    Some(GameAction {
        name,
        label_key,
        bindings,
        axis,
        activation_mode: Some(activation_mode),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An excerpt of 5.0's `defaultProfile.xml`.
    fn excerpt() -> ParsedBindings {
        parse_default_profile(include_str!("../tests/fixtures/defaultProfile-excerpt.xml")).unwrap()
    }

    fn mode(bindings: &ParsedBindings, map: &str, action: &str) -> (u128, u32) {
        let (_, action) = bindings.find_exact(map, action).unwrap();
        let mode = action.activation_mode.unwrap();
        (mode.press_threshold.as_millis(), mode.taps)
    }

    #[test]
    fn the_games_activation_modes() {
        let modes = excerpt().activation_modes;
        assert_eq!(modes.len(), 18);
        let of = |name: &str| (modes[name].press_threshold.as_millis(), modes[name].taps);
        // At once, also where the release counts or must come soon.
        for name in ["press", "tap", "hold", "all", "smart_toggle"] {
            assert_eq!(of(name), (0, 1), "{name}");
        }
        assert_eq!(of("delayed_press_quicker"), (150, 1));
        assert_eq!(of("delayed_press"), (250, 1));
        assert_eq!(of("delayed_press_medium"), (500, 1));
        assert_eq!(of("delayed_press_long"), (1500, 1));
        assert_eq!(of("delayed_hold"), (250, 1));
        assert_eq!(of("delayed_hold_long"), (1500, 1));
        assert_eq!(of("double_tap"), (0, 2));
        assert_eq!(of("double_tap_nonblocking"), (0, 2));
    }

    #[test]
    fn actions_have_the_mode_they_name_or_describe() {
        let b = excerpt();
        let of = |map, action| mode(&b, map, action);
        assert_eq!(
            of("spaceship_movement", "v_master_mode_cycle_long"),
            (250, 1)
        );
        assert_eq!(of("spaceship_general", "v_self_destruct"), (500, 1));
        assert_eq!(of("spaceship_power", "v_power_throttle_min"), (0, 2));
        assert_eq!(of("spaceship_power", "v_power_toggle"), (0, 1));
        // Its own attributes: only while held, or on the press already.
        let held = "v_engineering_assignment_engine_max";
        assert_eq!(of("spaceship_power", held), (250, 1));
        let both = "v_weapon_countermeasure_decoy_launch";
        assert_eq!(of("spaceship_defensive", both), (0, 1));
        // Written `ActivationMode`.
        assert_eq!(of("stopwatch", "stopwatch_reset"), (250, 1));
    }

    #[test]
    fn a_device_can_have_its_own_mode() {
        let b = excerpt();
        let (_, roll) = b.find_exact("prone", "prone_rollleft").unwrap();
        let key = roll.executable_binding().unwrap();
        assert_eq!(key.input, "q");
        assert_eq!(key.activation_mode, Some(b.activation_modes["double_tap"]));
    }

    #[test]
    fn an_axis_is_nothing_to_press() {
        let b = excerpt();
        let action = |map, name| b.find_exact(map, name).unwrap().1;
        let look = action("spaceship_movement", "v_pitch_mouse");
        assert!(look.is_axis() && look.executable_binding().is_none());
        // Of a stick only, or bound to nothing.
        assert!(action("spaceship_movement", "v_roll").is_axis());
        assert!(action("spaceship_movement", "v_strafe_vertical").is_axis());
        assert!(action("spaceship_movement", "v_roll_mouse").is_axis());
        // A direction can be pressed.
        assert!(!action("spaceship_view", "v_view_yaw_left").is_axis());
        // Has a button as well.
        let mouse = action("default", "flashui_mouse");
        assert!(!mouse.is_axis());
        assert_eq!(mouse.executable_binding().unwrap().input, "mouse1");
        // Not bound at all.
        assert!(!action("stopwatch", "stopwatch_reset").is_axis());
    }

    #[test]
    fn parse_attribute_format() {
        // Real SC defaultProfile format: bindings as attributes on <action>
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<profile version="1">
  <ActivationModes>
    <ActivationMode name="press" onPress="1"/>
    <ActivationMode name="tap" onPress="0" onHold="0" onRelease="1"/>
  </ActivationModes>
  <actionmap name="seat_general" UILabel="@ui_CGSeatGeneral" UICategory="@ui_CCSeatGeneral">
    <action name="v_emergency_exit" activationMode="tap" keyboard="u+lshift" joystick=" " UILabel="@ui_CIEmergencyExit"/>
    <action name="v_eject" activationMode="press" keyboard="ralt+y" gamepad=" " joystick=" " UILabel="@ui_CIEject"/>
    <action name="v_toggle_mining_mode" activationMode="press" keyboard="m" gamepad=" " joystick=" " UILabel="@ui_CIMiningMode"/>
    <action name="v_unbound_action" activationMode="press" keyboard=" " gamepad=" " UILabel="@ui_Unbound"/>
  </actionmap>
</profile>"#;

        let result = parse_default_profile(xml).unwrap();

        assert_eq!(result.activation_modes.len(), 2);
        assert_eq!(result.action_maps.len(), 1);

        let map = &result.action_maps[0];
        assert_eq!(map.name.as_ref(), "seat_general");
        assert_eq!(map.actions.len(), 4);

        // v_emergency_exit: keyboard="u+lshift" → key=u, modifier=lshift
        let exit = &map.actions[0];
        assert_eq!(exit.name.as_ref(), "v_emergency_exit");
        let kb = exit
            .bindings
            .iter()
            .find(|b| b.device == Device::Keyboard)
            .unwrap();
        assert_eq!(kb.input, "u");
        assert_eq!(kb.modifiers, vec!["lshift"]);
        // joystick=" " → should not produce a binding
        assert!(exit.bindings.iter().all(|b| b.device != Device::Joystick));

        // v_eject: keyboard="ralt+y" → key=y, modifier=ralt
        let eject = &map.actions[1];
        let kb = eject
            .bindings
            .iter()
            .find(|b| b.device == Device::Keyboard)
            .unwrap();
        assert_eq!(kb.input, "y");
        assert_eq!(kb.modifiers, vec!["ralt"]);

        // v_toggle_mining_mode: keyboard="m" → key=m, no modifiers
        let mining = &map.actions[2];
        let kb = mining
            .bindings
            .iter()
            .find(|b| b.device == Device::Keyboard)
            .unwrap();
        assert_eq!(kb.input, "m");
        assert!(kb.modifiers.is_empty());

        // v_unbound_action: keyboard=" " → no keyboard binding
        let unbound = &map.actions[3];
        assert!(
            unbound
                .bindings
                .iter()
                .all(|b| b.device != Device::Keyboard)
        );
    }

    #[test]
    fn parse_child_device_override() {
        // Some actions have device-specific child elements
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<profile version="1">
  <actionmap name="test" UILabel="@ui_Test">
    <action name="v_self_destruct" keyboard="backspace" UILabel="@ui_Destruct">
      <gamepad activationMode="delayed_press_medium" input="dpad_up+shoulderl"/>
    </action>
  </actionmap>
</profile>"#;

        let result = parse_default_profile(xml).unwrap();

        let action = &result.action_maps[0].actions[0];
        // keyboard attribute binding
        let kb = action
            .bindings
            .iter()
            .find(|b| b.device == Device::Keyboard)
            .unwrap();
        assert_eq!(kb.input, "backspace");
        // gamepad child element binding
        let gp = action
            .bindings
            .iter()
            .find(|b| b.device == Device::Gamepad)
            .unwrap();
        assert_eq!(gp.input, "dpad_up");
    }

    #[test]
    fn parse_inputdata_children() {
        // SC uses <inputdata> inside device child elements for some UI actions.
        // Without parsing these, autofill overwrites default bindings like
        // Enter→chat with generated combos (e.g. ralt+backslash).
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<profile version="1">
  <actionmap name="common" UILabel="@ui_Common" UICategory="@ui_CGUIGeneral">
    <action name="focus_on_chat_textinput" activationMode="press" joystick=" " gamepad=" ">
      <keyboard>
        <inputdata input="enter"/>
        <inputdata input="np_enter"/>
      </keyboard>
    </action>
  </actionmap>
  <actionmap name="ui_textfield" version="1">
    <action name="ui_textfield_enter" onPress="1" onRelease="1">
      <keyboard>
        <inputdata input="enter"/>
        <inputdata input="np_enter"/>
      </keyboard>
    </action>
  </actionmap>
  <actionmap name="flashui" version="1">
    <action name="flashui_return" onPress="1" onRelease="1" gamepad="a" joystick="button2">
      <keyboard>
        <inputdata input="enter"/>
        <inputdata input="np_enter"/>
      </keyboard>
    </action>
    <action name="flashui_mouse">
      <mouse>
        <inputdata input="mouse1"/>
        <inputdata input="maxis_x"/>
      </mouse>
    </action>
    <action name="ui_up" onPress="1" onHold="1" keyboard="up">
      <gamepad>
        <inputdata input="dpad_up"/>
        <inputdata input="thumbr_up"/>
      </gamepad>
    </action>
  </actionmap>
</profile>"#;

        let result = parse_default_profile(xml).unwrap();

        // focus_on_chat_textinput: keyboard bindings from <inputdata>
        let chat = &result.action_maps[0].actions[0];
        assert_eq!(chat.name.as_ref(), "focus_on_chat_textinput");
        let kb: Vec<_> = chat
            .bindings
            .iter()
            .filter(|b| b.device == Device::Keyboard)
            .collect();
        assert_eq!(kb.len(), 2, "expected enter + np_enter keyboard bindings");
        assert_eq!(kb[0].input, "enter");
        assert_eq!(kb[1].input, "np_enter");

        // ui_textfield_enter: keyboard bindings from <inputdata>
        let textfield = &result.action_maps[1].actions[0];
        assert_eq!(textfield.name.as_ref(), "ui_textfield_enter");
        let kb: Vec<_> = textfield
            .bindings
            .iter()
            .filter(|b| b.device == Device::Keyboard)
            .collect();
        assert_eq!(kb.len(), 2);
        assert_eq!(kb[0].input, "enter");

        // flashui_return: gamepad + joystick attributes + keyboard <inputdata>
        let flashui = &result.action_maps[2].actions[0];
        assert_eq!(flashui.name.as_ref(), "flashui_return");
        assert!(
            flashui.bindings.iter().any(|b| b.device == Device::Gamepad),
            "gamepad attribute binding missing"
        );
        assert!(
            flashui
                .bindings
                .iter()
                .any(|b| b.device == Device::Joystick),
            "joystick attribute binding missing"
        );
        let kb: Vec<_> = flashui
            .bindings
            .iter()
            .filter(|b| b.device == Device::Keyboard)
            .collect();
        assert_eq!(kb.len(), 2, "keyboard <inputdata> bindings missing");

        // flashui_mouse: mouse bindings from <inputdata>
        let mouse_action = &result.action_maps[2].actions[1];
        assert_eq!(mouse_action.name.as_ref(), "flashui_mouse");
        let mouse_bindings: Vec<_> = mouse_action
            .bindings
            .iter()
            .filter(|b| b.device == Device::Mouse)
            .collect();
        assert_eq!(mouse_bindings.len(), 2);
        assert_eq!(mouse_bindings[0].input, "mouse1");
        assert_eq!(mouse_bindings[1].input, "maxis_x");

        // ui_up: keyboard attribute + gamepad <inputdata>
        let ui_up = &result.action_maps[2].actions[2];
        assert_eq!(ui_up.name.as_ref(), "ui_up");
        let gp: Vec<_> = ui_up
            .bindings
            .iter()
            .filter(|b| b.device == Device::Gamepad)
            .collect();
        assert_eq!(gp.len(), 2, "gamepad <inputdata> bindings missing");
        assert_eq!(gp[0].input, "dpad_up");
        assert_eq!(gp[1].input, "thumbr_up");
        // keyboard attribute should still be parsed
        assert!(
            ui_up
                .bindings
                .iter()
                .any(|b| b.device == Device::Keyboard && b.input == "up"),
            "keyboard attribute binding missing"
        );
    }
}

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use tracing::debug;

use super::model::*;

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
            if let Some(mode) = parse_activation_mode(&mode_node) {
                activation_modes.insert(mode.name.clone(), mode);
            }
        }
    }
    debug!("Parsed {} activation modes", activation_modes.len());

    // Parse action maps (under <actionmap name="...">)
    for map_node in root.children().filter(|n| n.has_tag_name("actionmap")) {
        if let Some(map) = parse_action_map(&map_node) {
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

fn parse_activation_mode(node: &roxmltree::Node) -> Option<ActivationMode> {
    let name = node.attribute("name")?.to_string();
    let on_press_str = node.attribute("onPress").unwrap_or("press");
    let on_press = match on_press_str.to_lowercase().as_str() {
        "press" | "pp_press" => ActivationBehavior::Press,
        "hold" | "pp_hold" => ActivationBehavior::Hold,
        "release" | "pp_release" => ActivationBehavior::Release,
        "doubletap" | "pp_doubletap" => ActivationBehavior::DoubleTap,
        _ => ActivationBehavior::Press,
    };

    let hold_trigger_delay = node
        .attribute("holdTriggerDelay")
        .and_then(|s| s.parse().ok());
    let hold_repeat_delay = node
        .attribute("holdRepeatDelay")
        .and_then(|s| s.parse().ok());

    Some(ActivationMode {
        name,
        on_press,
        hold_trigger_delay,
        hold_repeat_delay,
    })
}

fn parse_action_map(node: &roxmltree::Node) -> Option<ActionMap> {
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
        if let Some(action) = parse_game_action(&action_node) {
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

/// Device attribute names and their corresponding device types.
const DEVICE_ATTRS: &[(&str, Device)] = &[
    ("keyboard", Device::Keyboard),
    ("mouse", Device::Mouse),
    ("joystick", Device::Joystick),
    ("gamepad", Device::Gamepad),
];

fn parse_game_action(node: &roxmltree::Node) -> Option<GameAction> {
    let name = node.attribute("name")?;
    let name: Arc<str> = Arc::from(name);

    // The UILabel attribute, else the key named after the action itself.
    let ui_label_key = node.attribute("UILabel").unwrap_or("");
    let label_key: Arc<str> = if !ui_label_key.is_empty() {
        Arc::from(ui_label_key)
    } else {
        Arc::from(format!("@ui_{name}"))
    };

    let activation_mode = node.attribute("activationMode").map(|s| s.to_string());

    let mut bindings = Vec::new();

    // 1. Parse device attribute bindings (defaultProfile format)
    //    e.g. keyboard="ralt+y", gamepad="shoulderl+a"
    for &(attr, device) in DEVICE_ATTRS {
        if let Some(value) = node.attribute(attr)
            && let Some(binding) = parse_attribute_binding(value, device, attr)
        {
            bindings.push(binding);
        }
    }

    // 2. Parse device-specific child overrides (e.g. <gamepad input="..."/>)
    //    Also handles <inputdata> children inside device elements, e.g.:
    //      <keyboard><inputdata input="enter"/></keyboard>
    for &(tag, device) in DEVICE_ATTRS {
        for child in node.children().filter(|n| n.has_tag_name(tag)) {
            if let Some(value) = child.attribute("input") {
                if let Some(binding) = parse_attribute_binding(value, device, tag) {
                    bindings.push(binding);
                }
            } else {
                for inputdata in child.children().filter(|n| n.has_tag_name("inputdata")) {
                    if let Some(value) = inputdata.attribute("input")
                        && let Some(binding) = parse_attribute_binding(value, device, tag)
                    {
                        bindings.push(binding);
                    }
                }
            }
        }
    }

    // 3. Parse <rebind> child elements (user overlay / alternate format)
    for rebind in node.children().filter(|n| n.has_tag_name("rebind")) {
        if let Some(binding) = parse_rebind_binding(&rebind) {
            bindings.push(binding);
        }
    }

    // 4. Parse <states> children (toggle state declarations)
    let mut states = Vec::new();
    if let Some(states_node) = node.children().find(|n| n.has_tag_name("states")) {
        for state_node in states_node.children().filter(|n| n.has_tag_name("state")) {
            if let Some(state_name) = state_node.attribute("name") {
                states.push(ActionState {
                    name: state_name.to_string(),
                    label_key: state_node.attribute("UILabel").unwrap_or("").to_string(),
                });
            }
        }
    }

    Some(GameAction {
        name,
        label_key,
        bindings,
        activation_mode,
        states,
    })
}

/// Parse a binding from a device attribute value like "ralt+y" or "m".
///
/// The value may contain modifiers separated by `+`. Modifier keys are identified
/// from a known list (lshift, rshift, lctrl, rctrl, lalt, ralt). The remaining
/// non-modifier part is the main key.
fn parse_attribute_binding(value: &str, device: Device, device_prefix: &str) -> Option<Binding> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == " " {
        return None;
    }

    let parts: Vec<&str> = trimmed.split('+').collect();
    let mut modifiers = Vec::new();
    let mut main_key = None;

    for part in &parts {
        if is_modifier_key(part) {
            modifiers.push(part.to_string());
        } else if main_key.is_none() {
            // First non-modifier part is the main key
            main_key = Some(*part);
        } else {
            // Subsequent non-modifier parts are device-specific modifiers
            // (e.g. gamepad "shoulderl" in "dpad_up+shoulderl")
            modifiers.push(part.to_string());
        }
    }

    // If all parts are modifiers, the last one is the main key (standalone modifier press)
    let popped;
    if main_key.is_none() && !modifiers.is_empty() {
        popped = modifiers.pop().unwrap();
        main_key = Some(&popped);
    }

    let key = main_key?;
    let input = format!("{device_prefix}+{key}");

    Some(Binding {
        device,
        input,
        modifiers,
    })
}

/// Parse a binding from a <rebind input="kb1_f"/> element.
fn parse_rebind_binding(node: &roxmltree::Node) -> Option<Binding> {
    let input = node.attribute("input")?;
    if input.is_empty() || input == " " {
        return None;
    }

    let device = detect_device(input);

    Some(Binding {
        device,
        input: input.to_string(),
        modifiers: Vec::new(),
    })
}

pub(crate) fn is_modifier_key(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "lshift" | "rshift" | "lctrl" | "rctrl" | "lalt" | "ralt"
    )
}

/// Detect the input device from the binding string prefix.
fn detect_device(input: &str) -> Device {
    let lower = input.to_lowercase();
    if lower.starts_with("kb") || lower.starts_with("keyboard") {
        Device::Keyboard
    } else if lower.starts_with("mo") || lower.starts_with("mouse") {
        Device::Mouse
    } else if lower.starts_with("gp") || lower.starts_with("gamepad") || lower.starts_with("xi_") {
        Device::Gamepad
    } else if lower.starts_with("js") || lower.starts_with("joystick") {
        Device::Joystick
    } else {
        // Default to keyboard for unrecognized prefixes
        Device::Keyboard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_device_from_input() {
        assert_eq!(detect_device("kb1_f"), Device::Keyboard);
        assert_eq!(detect_device("keyboard+f"), Device::Keyboard);
        assert_eq!(detect_device("mo1_button1"), Device::Mouse);
        assert_eq!(detect_device("mouse+button1"), Device::Mouse);
        assert_eq!(detect_device("gp1_a"), Device::Gamepad);
        assert_eq!(detect_device("xi_a"), Device::Gamepad);
        assert_eq!(detect_device("js1_button1"), Device::Joystick);
        assert_eq!(detect_device("joystick+button1"), Device::Joystick);
    }

    #[test]
    fn parse_rebind_format() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<ActionMaps>
  <ActivationModes>
    <ActivationMode name="press" onPress="pp_press"/>
    <ActivationMode name="hold" onPress="pp_hold" holdTriggerDelay="0.5"/>
  </ActivationModes>
  <actionmap name="spaceship_general" UICategory="@ui_CCSpaceFlight">
    <action name="v_power_toggle" UILabel="@ui_CIPowerToggle" activationMode="press">
      <rebind input="kb1_f"/>
    </action>
    <action name="v_strafe_forward" UILabel="@ui_CIStrafeForward">
      <rebind input="kb1_w"/>
      <rebind input="js1_y"/>
    </action>
  </actionmap>
</ActionMaps>"#;

        let result = parse_default_profile(xml).unwrap();

        assert_eq!(result.activation_modes.len(), 2);
        assert!(result.activation_modes.contains_key("press"));
        assert!(result.activation_modes.contains_key("hold"));

        assert_eq!(result.action_maps.len(), 1);
        let map = &result.action_maps[0];
        assert_eq!(map.name.as_ref(), "spaceship_general");
        assert_eq!(map.actions.len(), 2);

        let power = &map.actions[0];
        assert_eq!(power.name.as_ref(), "v_power_toggle");
        assert_eq!(power.bindings.len(), 1);
        assert_eq!(power.bindings[0].device, Device::Keyboard);

        let strafe = &map.actions[1];
        assert_eq!(strafe.bindings.len(), 2);
        assert_eq!(strafe.bindings[0].device, Device::Keyboard);
        assert_eq!(strafe.bindings[1].device, Device::Joystick);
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
        assert_eq!(kb.input, "keyboard+u");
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
        assert_eq!(kb.input, "keyboard+y");
        assert_eq!(kb.modifiers, vec!["ralt"]);

        // v_toggle_mining_mode: keyboard="m" → key=m, no modifiers
        let mining = &map.actions[2];
        let kb = mining
            .bindings
            .iter()
            .find(|b| b.device == Device::Keyboard)
            .unwrap();
        assert_eq!(kb.input, "keyboard+m");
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
        assert_eq!(kb.input, "keyboard+backspace");
        // gamepad child element binding
        let gp = action
            .bindings
            .iter()
            .find(|b| b.device == Device::Gamepad)
            .unwrap();
        assert_eq!(gp.input, "gamepad+dpad_up");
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
        assert_eq!(kb[0].input, "keyboard+enter");
        assert_eq!(kb[1].input, "keyboard+np_enter");

        // ui_textfield_enter: keyboard bindings from <inputdata>
        let textfield = &result.action_maps[1].actions[0];
        assert_eq!(textfield.name.as_ref(), "ui_textfield_enter");
        let kb: Vec<_> = textfield
            .bindings
            .iter()
            .filter(|b| b.device == Device::Keyboard)
            .collect();
        assert_eq!(kb.len(), 2);
        assert_eq!(kb[0].input, "keyboard+enter");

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
        assert_eq!(mouse_bindings[0].input, "mouse+mouse1");
        assert_eq!(mouse_bindings[1].input, "mouse+maxis_x");

        // ui_up: keyboard attribute + gamepad <inputdata>
        let ui_up = &result.action_maps[2].actions[2];
        assert_eq!(ui_up.name.as_ref(), "ui_up");
        let gp: Vec<_> = ui_up
            .bindings
            .iter()
            .filter(|b| b.device == Device::Gamepad)
            .collect();
        assert_eq!(gp.len(), 2, "gamepad <inputdata> bindings missing");
        assert_eq!(gp[0].input, "gamepad+dpad_up");
        assert_eq!(gp[1].input, "gamepad+thumbr_up");
        // keyboard attribute should still be parsed
        assert!(
            ui_up
                .bindings
                .iter()
                .any(|b| b.device == Device::Keyboard && b.input == "keyboard+up"),
            "keyboard attribute binding missing"
        );
    }
}

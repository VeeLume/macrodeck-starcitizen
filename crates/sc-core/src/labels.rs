//! Display text: localization keys resolved through holotable's `LocaleMap`,
//! with a humanized fallback, and key names for display.

use sc_extract::LocaleMap;

use crate::model::{ActionMap, ActionState, Binding, GameAction};

/// Resolve a localization key, or `None` when the key is empty or unknown.
pub fn resolve<'a>(locale: &'a LocaleMap, key: &str) -> Option<&'a str> {
    if key.is_empty() {
        return None;
    }
    locale.resolve(key).filter(|s| !s.is_empty())
}

/// The map's label: its key resolved, else the humanized key or map name.
pub fn map_label(map: &ActionMap, locale: &LocaleMap) -> String {
    match resolve(locale, &map.label_key) {
        Some(text) => strip_press_suffix(text).to_string(),
        None if !map.label_key.is_empty() => humanize_label(&map.label_key),
        None => humanize_label(&map.name),
    }
}

/// The action's label: its key resolved, else the humanized key.
pub fn action_label(action: &GameAction, locale: &LocaleMap) -> String {
    match resolve(locale, &action.label_key) {
        Some(text) => strip_press_suffix(text).to_string(),
        None => humanize_label(&action.label_key),
    }
}

/// A vehicle's name by its class (`ANVL_Arrow` → "Anvil Arrow"), else the class
/// with spaces.
pub fn vehicle_name(class: &str, locale: &LocaleMap) -> String {
    resolve(locale, &format!("vehicle_Name{class}"))
        .map(str::to_string)
        .unwrap_or_else(|| class.replace('_', " "))
}

/// The state's label: its key resolved, else the state name.
pub fn state_label(state: &ActionState, locale: &LocaleMap) -> String {
    resolve(locale, &state.label_key)
        .map(str::to_string)
        .unwrap_or_else(|| state.name.clone())
}

/// Format a binding for display: `keyboard+f2` with `[ralt, rctrl]` → `RAlt+RCtrl+F2`.
pub fn format_binding(b: &Binding) -> String {
    let key = b
        .input
        .strip_prefix("keyboard+")
        .or_else(|| b.input.strip_prefix("mouse+"))
        .unwrap_or(&b.input);
    let display_key = humanize_key(key);
    if b.modifiers.is_empty() {
        display_key
    } else {
        let mods: Vec<String> = b.modifiers.iter().map(|m| humanize_key(m)).collect();
        format!("{}+{}", mods.join("+"), display_key)
    }
}

/// Humanize a raw action/label key by stripping prefixes and splitting on boundaries.
///
/// Examples:
/// - `@ui_CGSeatGeneral` → "CG Seat General"
/// - `v_power_toggle` → "V Power Toggle"
pub fn humanize_label(raw: &str) -> String {
    let s = raw
        .strip_prefix('@')
        .unwrap_or(raw)
        .strip_prefix("ui_")
        .unwrap_or(raw.strip_prefix('@').unwrap_or(raw));

    let mut words = Vec::new();
    let mut current = String::new();

    for ch in s.chars() {
        if ch == '_' || ch == '-' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else if ch.is_uppercase() && !current.is_empty() {
            // camelCase boundary: "SeatGeneral" -> "Seat", "General"
            let last_was_upper = current.chars().last().is_some_and(|c| c.is_uppercase());
            if !last_was_upper {
                words.push(std::mem::take(&mut current));
            }
            current.push(ch);
        } else if ch.is_lowercase() && current.len() >= 2 {
            // Acronym-to-word boundary: "CGSeat" -> "CG", "Seat"
            let last_was_upper = current.chars().last().is_some_and(|c| c.is_uppercase());
            if last_was_upper {
                // Split: move the last uppercase char to start a new word
                let last = current.pop().unwrap();
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
                current.push(last);
            }
            current.push(ch);
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }

    words
        .iter()
        .map(|w| title_case(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Strip " (Short Press)" or " (Long Press)" suffixes from labels.
pub fn strip_press_suffix(label: &str) -> &str {
    label
        .strip_suffix(" (Short Press)")
        .or_else(|| label.strip_suffix(" (Long Press)"))
        .unwrap_or(label)
}

fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut result = first.to_uppercase().to_string();
            for ch in chars {
                result.push(ch);
            }
            result
        }
    }
}

/// Capitalize a SC key name for display: `lshift` → `LShift`, `f2` → `F2`, `np_7` → `NP7`.
pub fn humanize_key(name: &str) -> String {
    let lower = name.to_lowercase();
    match lower.as_str() {
        "lshift" => "LShift".into(),
        "rshift" => "RShift".into(),
        "lctrl" => "LCtrl".into(),
        "rctrl" => "RCtrl".into(),
        "lalt" => "LAlt".into(),
        "ralt" => "RAlt".into(),
        "space" => "Space".into(),
        "enter" | "return" => "Enter".into(),
        "escape" | "esc" => "Esc".into(),
        "tab" => "Tab".into(),
        "backspace" => "Backspace".into(),
        "delete" | "del" => "Del".into(),
        "insert" | "ins" => "Ins".into(),
        "capslock" => "CapsLock".into(),
        "numlock" => "NumLock".into(),
        "scrolllock" => "ScrollLock".into(),
        "pgup" | "pageup" => "PgUp".into(),
        "pgdn" | "pagedown" => "PgDn".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "printscreen" | "print" => "PrtSc".into(),
        "pause" => "Pause".into(),
        "minus" => "-".into(),
        "equals" | "equal" => "=".into(),
        "comma" => ",".into(),
        "period" | "dot" => ".".into(),
        "slash" => "/".into(),
        "backslash" => "\\".into(),
        "semicolon" => ";".into(),
        "apostrophe" | "quote" => "'".into(),
        "grave" | "tilde" => "`".into(),
        "lbracket" => "[".into(),
        "rbracket" => "]".into(),
        s if s.starts_with("np_") => format!("NP{}", &name[3..]),
        s if s.starts_with("numpad_") => format!("NP{}", &name[7..]),
        s if s.starts_with("mouse") => name.to_uppercase(),
        s if s.starts_with("button") => name.to_uppercase(),
        s if s.starts_with("mwheel_") => {
            if s.ends_with("up") {
                "ScrollUp".into()
            } else {
                "ScrollDown".into()
            }
        }
        _ => name.to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Device;

    #[test]
    fn humanize_ui_prefix() {
        assert_eq!(humanize_label("@ui_CGSeatGeneral"), "CG Seat General");
    }

    #[test]
    fn humanize_underscore() {
        assert_eq!(humanize_label("v_power_toggle"), "V Power Toggle");
    }

    #[test]
    fn humanize_plain() {
        assert_eq!(humanize_label("fire"), "Fire");
    }

    #[test]
    fn strip_press_suffixes() {
        assert_eq!(
            strip_press_suffix("Toggle Power (Short Press)"),
            "Toggle Power"
        );
        assert_eq!(
            strip_press_suffix("Toggle Power (Long Press)"),
            "Toggle Power"
        );
        assert_eq!(strip_press_suffix("Toggle Power"), "Toggle Power");
    }

    #[test]
    fn format_binding_with_modifiers() {
        let b = Binding {
            device: Device::Keyboard,
            input: "keyboard+f2".into(),
            modifiers: vec!["ralt".into(), "rctrl".into()],
        };
        assert_eq!(format_binding(&b), "RAlt+RCtrl+F2");
    }

    #[test]
    fn resolve_falls_back_to_humanized_key() {
        let locale = LocaleMap::new();
        let action = GameAction {
            name: "v_power_toggle".into(),
            label_key: "@ui_v_power_toggle".into(),
            bindings: vec![],
            activation_mode: None,
            states: vec![],
        };
        assert_eq!(action_label(&action, &locale), "V Power Toggle");
    }
}

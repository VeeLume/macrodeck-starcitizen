//! How the game writes an input: `ralt+y` in `defaultProfile.xml`, where the
//! attribute names the device, and `kb1_ralt+y` in the user's files, where a
//! prefix does. Everything that reads one goes through here, so a [`Binding`]
//! always has its key and modifiers in the same form.

use crate::model::{Binding, Device};

/// The keys that count as modifiers next to another key.
pub const MODIFIERS: [&str; 6] = ["lctrl", "rctrl", "lalt", "ralt", "lshift", "rshift"];

/// Whether `key` (as in [`Binding::input`]) is a modifier.
pub fn is_modifier(key: &str) -> bool {
    MODIFIERS.contains(&key)
}

/// Whether `key` (as in [`Binding::input`]) is an axis of `device`: the mouse,
/// its wheel as a whole, the head tracking or a stick. It is moved and has no
/// press.
pub fn is_axis(device: Device, key: &str) -> bool {
    match device {
        // The game lists some mouse axes as keys.
        Device::Keyboard | Device::Mouse => key.starts_with("maxis_") || key.starts_with("hmd_"),
        Device::Gamepad => matches!(key, "thumblx" | "thumbly" | "thumbrx" | "thumbry"),
        Device::Joystick => {
            matches!(key, "x" | "y" | "z" | "rotx" | "roty" | "rotz") || key.starts_with("slider")
        }
    }
}

/// An input of the user's files, taken apart: `js2_button3` is device
/// joystick, instance `2`, keys `button3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceInput<'a> {
    pub device: Device,
    pub instance: &'a str,
    /// Blank where the user cleared the binding (`js2_ `).
    pub keys: &'a str,
}

/// Take `input` apart, or `None` without a known device prefix.
pub fn split_device(input: &str) -> Option<DeviceInput<'_>> {
    let (prefix, keys) = input.split_once('_')?;
    let (name, instance) = prefix.split_at(prefix.find(|c: char| c.is_ascii_digit())?);
    let device = match name {
        "kb" => Device::Keyboard,
        "mo" => Device::Mouse,
        "gp" => Device::Gamepad,
        "js" => Device::Joystick,
        _ => return None,
    };
    Some(DeviceInput {
        device,
        instance,
        keys,
    })
}

/// The binding `keys` (`ralt+y`, without a device prefix) stand for on
/// `device`; `None` when blank.
///
/// The key is the first part that is no modifier, whatever the order: the game
/// writes `u+lshift` as well. With modifiers only, the last one is the key.
/// Further parts are modifiers of the device, such as a gamepad's `shoulderl`.
pub fn parse_keys(device: Device, keys: &str) -> Option<Binding> {
    let mut parts: Vec<String> = keys
        .split('+')
        .map(normalize)
        .filter(|part| !part.is_empty())
        .collect();
    let last = parts.len().checked_sub(1)?;
    let key = parts.iter().position(|p| !is_modifier(p)).unwrap_or(last);
    Some(Binding {
        device,
        input: parts.remove(key),
        modifiers: parts,
        activation_mode: None,
    })
}

/// Lowercase, and `np_1` for `numpad_1`: the game's own name for it.
pub fn normalize(key: &str) -> String {
    let key = key.trim().to_lowercase();
    match key.strip_prefix("numpad_") {
        Some(rest) => format!("np_{rest}"),
        None => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Option<(String, Vec<String>)> {
        parse_keys(Device::Keyboard, text).map(|b| (b.input, b.modifiers))
    }

    fn some(key: &str, modifiers: &[&str]) -> Option<(String, Vec<String>)> {
        let modifiers = modifiers.iter().map(|m| m.to_string()).collect();
        Some((key.to_string(), modifiers))
    }

    #[test]
    fn a_device_prefix_is_taken_apart() {
        let split = |input| split_device(input).map(|i| (i.device, i.instance, i.keys));
        assert_eq!(split("kb1_f"), Some((Device::Keyboard, "1", "f")));
        assert_eq!(
            split("mo1_mwheel_up"),
            Some((Device::Mouse, "1", "mwheel_up"))
        );
        assert_eq!(split("gp1_a"), Some((Device::Gamepad, "1", "a")));
        assert_eq!(
            split("js12_button3"),
            Some((Device::Joystick, "12", "button3"))
        );
        assert_eq!(split("js4_ "), Some((Device::Joystick, "4", " ")));
        for none in ["", " ", "f", "np_1", "xx1_f"] {
            assert_eq!(split(none), None, "{none:?}");
        }
    }

    #[test]
    fn the_key_is_found_among_the_modifiers() {
        assert_eq!(keys("m"), some("m", &[]));
        assert_eq!(keys("ralt+y"), some("y", &["ralt"]));
        assert_eq!(keys("u+lshift"), some("u", &["lshift"]));
        assert_eq!(keys("ralt+rctrl+f2"), some("f2", &["ralt", "rctrl"]));
        assert_eq!(keys("lalt+lshift"), some("lshift", &["lalt"]));
        assert_eq!(keys("dpad_up+shoulderl"), some("dpad_up", &["shoulderl"]));
        assert_eq!(keys(" "), None);
        assert_eq!(keys(""), None);
    }

    #[test]
    fn names_have_one_form() {
        assert_eq!(keys("LAlt+numpad_7"), some("np_7", &["lalt"]));
        assert_eq!(keys("HMD_Yaw"), some("hmd_yaw", &[]));
    }

    #[test]
    fn an_axis_belongs_to_its_device() {
        for (device, key) in [
            (Device::Keyboard, "hmd_yaw"),
            (Device::Keyboard, "maxis_z"),
            (Device::Mouse, "maxis_x"),
            (Device::Gamepad, "thumblx"),
            (Device::Joystick, "rotz"),
            (Device::Joystick, "slider1"),
        ] {
            assert!(is_axis(device, key), "{device:?} {key}");
        }
        for (device, key) in [
            (Device::Keyboard, "x"),
            (Device::Gamepad, "x"),
            (Device::Gamepad, "thumbl_left"),
            (Device::Mouse, "mwheel_up"),
            (Device::Joystick, "button1"),
        ] {
            assert!(!is_axis(device, key), "{device:?} {key}");
        }
    }
}

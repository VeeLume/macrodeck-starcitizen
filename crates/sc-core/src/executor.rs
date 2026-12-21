use std::fmt;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::Duration;

use deck_input::{
    Action, ExecuteResult, InputCombo, Key, Modifiers, MouseButton, RawInputExecutor,
    ScrollDirection,
};
use tracing::{debug, warn};

use crate::model::{Binding, Device, GameAction};

/// Added to the time a long press needs, so that the game has surely seen it.
const HOLD_MARGIN: Duration = Duration::from_millis(50);
/// How long a tap of a double tap is down, and the pause after it. Each lasts a
/// few frames of the game, and two taps are still quick.
const TAP_HOLD: Duration = Duration::from_millis(50);
const TAP_GAP: Duration = Duration::from_millis(50);
/// Between a modifier and its key.
const MODIFIER_GAP: Duration = Duration::from_millis(10);

/// The keys to press for a binding, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPress {
    /// With how long the key stays down for a tap.
    pub combo: InputCombo,
    /// How often the key is pressed: 2 for a double tap.
    pub taps: u32,
}

impl fmt::Display for KeyPress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.combo.fmt(f)
    }
}

/// Convert a game action's binding into the keys to press.
///
/// Supports keyboard keys, mouse buttons, and scroll wheel. SC sometimes stores
/// mouse inputs (mouse1, mwheel_down, etc.) in the `keyboard` attribute, so we
/// accept `Device::Keyboard` bindings and map the key name to the correct input type.
///
/// Returns `None` if the binding's device is unsupported (joystick, gamepad) or the
/// key name can't be mapped.
pub fn binding_to_press(binding: &Binding, action: &GameAction) -> Option<KeyPress> {
    // Only keyboard and mouse bindings can be simulated
    if !matches!(binding.device, Device::Keyboard | Device::Mouse) {
        return None;
    }

    let mut combo = match sc_name_to_action(&binding.input)? {
        Action::Key(key) => InputCombo::key(key),
        Action::Mouse(button) => InputCombo::mouse(button),
        Action::Scroll(direction, amount) => InputCombo::scroll(direction, amount),
    };

    for modifier in &binding.modifiers {
        if let Some(m) = sc_name_to_modifier(modifier) {
            combo = combo.also(m);
        } else {
            warn!(modifier, "Unknown SC modifier name");
        }
    }

    let mode = binding
        .activation_mode
        .or(action.activation_mode)
        .unwrap_or_default();
    if !mode.press_threshold.is_zero() {
        combo = combo.held(mode.press_threshold + HOLD_MARGIN);
    } else if mode.taps > 1 {
        combo = combo.held(TAP_HOLD);
    }

    debug!(input = binding.input, ?mode, "Mapped SC binding to input");
    Some(KeyPress {
        combo,
        taps: mode.taps,
    })
}

/// Map a Star Citizen key name to an `Action` (keyboard key, mouse button, or scroll).
///
/// SC sometimes stores mouse inputs in the `keyboard` attribute (e.g. `keyboard="mouse1"`),
/// so this function tries all input types regardless of the source attribute.
fn sc_name_to_action(name: &str) -> Option<Action> {
    // Try mouse/scroll first (more specific names, avoids false keyboard matches)
    if let Some(btn) = sc_name_to_mouse_button(name) {
        return Some(Action::Mouse(btn));
    }
    if let Some(dir) = sc_name_to_scroll(name) {
        return Some(Action::Scroll(dir, 1));
    }
    sc_key_to_key(name).map(Action::Key)
}

/// Map a Star Citizen key name (see [`Binding::input`]) to a `Key` enum variant.
///
/// Key variant names follow W3C UIEvents KeyboardEvent.code convention.
fn sc_key_to_key(name: &str) -> Option<Key> {
    match name {
        // Letters
        "a" => Some(Key::KeyA),
        "b" => Some(Key::KeyB),
        "c" => Some(Key::KeyC),
        "d" => Some(Key::KeyD),
        "e" => Some(Key::KeyE),
        "f" => Some(Key::KeyF),
        "g" => Some(Key::KeyG),
        "h" => Some(Key::KeyH),
        "i" => Some(Key::KeyI),
        "j" => Some(Key::KeyJ),
        "k" => Some(Key::KeyK),
        "l" => Some(Key::KeyL),
        "m" => Some(Key::KeyM),
        "n" => Some(Key::KeyN),
        "o" => Some(Key::KeyO),
        "p" => Some(Key::KeyP),
        "q" => Some(Key::KeyQ),
        "r" => Some(Key::KeyR),
        "s" => Some(Key::KeyS),
        "t" => Some(Key::KeyT),
        "u" => Some(Key::KeyU),
        "v" => Some(Key::KeyV),
        "w" => Some(Key::KeyW),
        "x" => Some(Key::KeyX),
        "y" => Some(Key::KeyY),
        "z" => Some(Key::KeyZ),

        // Number row
        "0" => Some(Key::Digit0),
        "1" => Some(Key::Digit1),
        "2" => Some(Key::Digit2),
        "3" => Some(Key::Digit3),
        "4" => Some(Key::Digit4),
        "5" => Some(Key::Digit5),
        "6" => Some(Key::Digit6),
        "7" => Some(Key::Digit7),
        "8" => Some(Key::Digit8),
        "9" => Some(Key::Digit9),

        // Function keys
        "f1" => Some(Key::F1),
        "f2" => Some(Key::F2),
        "f3" => Some(Key::F3),
        "f4" => Some(Key::F4),
        "f5" => Some(Key::F5),
        "f6" => Some(Key::F6),
        "f7" => Some(Key::F7),
        "f8" => Some(Key::F8),
        "f9" => Some(Key::F9),
        "f10" => Some(Key::F10),
        "f11" => Some(Key::F11),
        "f12" => Some(Key::F12),

        // Navigation / arrows
        "up" => Some(Key::ArrowUp),
        "down" => Some(Key::ArrowDown),
        "left" => Some(Key::ArrowLeft),
        "right" => Some(Key::ArrowRight),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "pgup" | "pageup" => Some(Key::PageUp),
        "pgdn" | "pagedown" => Some(Key::PageDown),

        // Editing
        "backspace" => Some(Key::Backspace),
        "delete" | "del" => Some(Key::Delete),
        "insert" | "ins" => Some(Key::Insert),
        "enter" | "return" => Some(Key::Enter),
        "tab" => Some(Key::Tab),
        "space" => Some(Key::Space),
        "escape" | "esc" => Some(Key::Escape),

        // Punctuation & symbols (W3C names)
        "minus" => Some(Key::Minus),
        "equals" | "equal" => Some(Key::Equal),
        "lbracket" | "[" => Some(Key::BracketLeft),
        "rbracket" | "]" => Some(Key::BracketRight),
        "backslash" => Some(Key::Backslash),
        "semicolon" => Some(Key::Semicolon),
        "apostrophe" | "quote" => Some(Key::Quote),
        "grave" | "tilde" => Some(Key::Backquote),
        "comma" => Some(Key::Comma),
        "period" | "dot" => Some(Key::Period),
        "slash" => Some(Key::Slash),

        // Numpad
        "np_0" => Some(Key::Numpad0),
        "np_1" => Some(Key::Numpad1),
        "np_2" => Some(Key::Numpad2),
        "np_3" => Some(Key::Numpad3),
        "np_4" => Some(Key::Numpad4),
        "np_5" => Some(Key::Numpad5),
        "np_6" => Some(Key::Numpad6),
        "np_7" => Some(Key::Numpad7),
        "np_8" => Some(Key::Numpad8),
        "np_9" => Some(Key::Numpad9),
        "np_add" => Some(Key::NumpadAdd),
        "np_subtract" => Some(Key::NumpadSubtract),
        "np_multiply" => Some(Key::NumpadMultiply),
        "np_divide" => Some(Key::NumpadDivide),
        "np_enter" => Some(Key::NumpadEnter),
        "np_period" | "np_decimal" => Some(Key::NumpadDecimal),
        "numlock" => Some(Key::NumLock),

        // Modifiers (as standalone keys)
        "lctrl" => Some(Key::ControlLeft),
        "rctrl" => Some(Key::ControlRight),
        "lalt" => Some(Key::AltLeft),
        "ralt" => Some(Key::AltRight),
        "lshift" => Some(Key::ShiftLeft),
        "rshift" => Some(Key::ShiftRight),

        // Lock / system keys
        "capslock" => Some(Key::CapsLock),
        "scrolllock" => Some(Key::ScrollLock),
        "printscreen" | "print" => Some(Key::PrintScreen),
        "pause" => Some(Key::Pause),

        _ => {
            warn!(key = name, "Unknown SC key name");
            None
        }
    }
}

/// Map a Star Citizen modifier key name to a `Modifiers` flag.
fn sc_name_to_modifier(name: &str) -> Option<Modifiers> {
    match name {
        "lctrl" => Some(Modifiers::CONTROL_LEFT),
        "rctrl" => Some(Modifiers::CONTROL_RIGHT),
        "lalt" => Some(Modifiers::ALT_LEFT),
        "ralt" => Some(Modifiers::ALT_RIGHT),
        "lshift" => Some(Modifiers::SHIFT_LEFT),
        "rshift" => Some(Modifiers::SHIFT_RIGHT),
        _ => None,
    }
}

/// Map a Star Citizen mouse button name to `MouseButton`.
///
/// SC uses `mouse1`/`mouse2`/`mouse3` in bindings. Also handles `button1` etc.
/// for bindings under the `mouse` device attribute.
fn sc_name_to_mouse_button(name: &str) -> Option<MouseButton> {
    match name {
        "mouse1" | "button1" => Some(MouseButton::Left),
        "mouse2" | "button2" => Some(MouseButton::Right),
        "mouse3" | "button3" => Some(MouseButton::Middle),
        "mouse4" | "button4" => Some(MouseButton::X1),
        "mouse5" | "button5" => Some(MouseButton::X2),
        _ => None,
    }
}

/// Map a Star Citizen scroll name to `ScrollDirection`.
fn sc_name_to_scroll(name: &str) -> Option<ScrollDirection> {
    match name {
        "mwheel_up" => Some(ScrollDirection::Up),
        "mwheel_down" => Some(ScrollDirection::Down),
        _ => None,
    }
}

/// Which part of a key press to simulate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Press and release, as often and as long as the activation mode needs.
    Tap,
    /// Press the modifiers and the key, and leave them down. For a double
    /// tap, after the first tap.
    Down,
    /// Release the key and the modifiers.
    Up,
}

/// Modifier bits and the keys that press them, in pressing order.
const MODIFIER_KEYS: &[(Modifiers, Key)] = &[
    (Modifiers::CONTROL_LEFT, Key::ControlLeft),
    (Modifiers::CONTROL_RIGHT, Key::ControlRight),
    (Modifiers::ALT_LEFT, Key::AltLeft),
    (Modifiers::ALT_RIGHT, Key::AltRight),
    (Modifiers::SHIFT_LEFT, Key::ShiftLeft),
    (Modifiers::SHIFT_RIGHT, Key::ShiftRight),
    (Modifiers::META_LEFT, Key::MetaLeft),
    (Modifiers::META_RIGHT, Key::MetaRight),
];

/// The modifier keys of `combo`, in pressing order.
fn modifier_keys(combo: &InputCombo) -> impl DoubleEndedIterator<Item = Key> {
    MODIFIER_KEYS
        .iter()
        .filter(|(bit, _)| combo.modifiers.contains(*bit))
        .map(|&(_, key)| key)
}

/// Lets one caller through at a time, in the order they came. Presses come on
/// threads of their own: without it a release could overtake the end of its
/// own double tap and leave the key down, and the modifiers of two presses
/// could mix. (A mutex alone keeps no order.)
struct Queue {
    /// The next number to hand out, and the one whose turn it is.
    numbers: Mutex<(u64, u64)>,
    next: Condvar,
}

/// The turn of one caller, until dropped.
struct Turn<'a>(&'a Queue);

impl Queue {
    const fn new() -> Self {
        Self {
            numbers: Mutex::new((0, 0)),
            next: Condvar::new(),
        }
    }

    fn numbers(&self) -> MutexGuard<'_, (u64, u64)> {
        self.numbers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait(&self) -> Turn<'_> {
        let mut numbers = self.numbers();
        let mine = numbers.0;
        numbers.0 += 1;
        while numbers.1 != mine {
            numbers = self
                .next
                .wait(numbers)
                .unwrap_or_else(PoisonError::into_inner);
        }
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.numbers().1 += 1;
        self.0.next.notify_all();
    }
}

static SENDING: Queue = Queue::new();

/// Simulate `phase` of `press`. Blocks while the key is held, and while an
/// earlier press is still being sent. A scroll has no up: `Down` and `Tap`
/// scroll, `Up` does nothing. When it fails, no key is left down.
pub fn send(executor: &dyn RawInputExecutor, press: &KeyPress, phase: Phase) -> ExecuteResult {
    let _turn = SENDING.wait();
    if phase != Phase::Up
        && let Err(e) = press_down(executor, press)
    {
        let _ = release(executor, &press.combo);
        return Err(e);
    }
    match phase {
        Phase::Tap => {
            sleep(press.combo.hold.unwrap_or_default());
            release(executor, &press.combo)
        }
        Phase::Down => Ok(()),
        Phase::Up => release(executor, &press.combo),
    }
}

/// Press the modifiers, do all taps but the last, and leave the key down.
fn press_down(executor: &dyn RawInputExecutor, press: &KeyPress) -> ExecuteResult {
    for key in modifier_keys(&press.combo) {
        executor.key_down(key)?;
    }
    if !press.combo.modifiers.is_empty() {
        sleep(MODIFIER_GAP);
    }
    for _ in 1..press.taps {
        action_down(executor, press.combo.action)?;
        sleep(TAP_HOLD);
        action_up(executor, press.combo.action)?;
        sleep(TAP_GAP);
    }
    action_down(executor, press.combo.action)
}

/// Release the key, then the modifiers. Tries all of them, whatever fails.
fn release(executor: &dyn RawInputExecutor, combo: &InputCombo) -> ExecuteResult {
    let mut result = action_up(executor, combo.action);
    if !combo.modifiers.is_empty() {
        sleep(MODIFIER_GAP);
    }
    for key in modifier_keys(combo).rev() {
        result = result.and(executor.key_up(key));
    }
    result
}

fn action_down(executor: &dyn RawInputExecutor, action: Action) -> ExecuteResult {
    match action {
        Action::Key(key) => executor.key_down(key),
        Action::Mouse(button) => executor.mouse_down(button),
        Action::Scroll(direction, amount) => {
            executor.scroll(direction, i32::try_from(amount).unwrap_or(1))
        }
    }
}

fn action_up(executor: &dyn RawInputExecutor, action: Action) -> ExecuteResult {
    match action {
        Action::Key(key) => executor.key_up(key),
        Action::Mouse(button) => executor.mouse_up(button),
        Action::Scroll(..) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use deck_input::InputExecutor;

    use super::*;
    use crate::input::parse_keys;
    use crate::model::ActivationMode;
    use crate::overlay::{apply_overlay, parse_user_overlay};
    use crate::parser::parse_default_profile;

    /// Notes what would be sent, and when. Fails on the event `fails`.
    #[derive(Default)]
    struct Recorder {
        events: Mutex<Vec<(String, Instant)>>,
        fails: Option<&'static str>,
    }

    impl Recorder {
        fn note(&self, event: String) -> ExecuteResult {
            if self.fails == Some(&*event) {
                return Err(deck_input::ExecuteError::ExecutionFailed(event));
            }
            self.events.lock().unwrap().push((event, Instant::now()));
            Ok(())
        }

        fn events(&self) -> Vec<String> {
            let events = self.events.lock().unwrap();
            events.iter().map(|(event, _)| event.clone()).collect()
        }

        /// The time from the event before `index` to it.
        fn before(&self, index: usize) -> Duration {
            let events = self.events.lock().unwrap();
            events[index].1 - events[index - 1].1
        }
    }

    impl InputExecutor for Recorder {
        fn execute(&self, combo: &InputCombo) -> ExecuteResult {
            unreachable!("sent {combo} at once")
        }
        fn type_text(&self, text: &str, _: Duration) -> ExecuteResult {
            unreachable!("typed {text}")
        }
    }

    impl RawInputExecutor for Recorder {
        fn key_down(&self, key: Key) -> ExecuteResult {
            self.note(format!("{key} down"))
        }
        fn key_up(&self, key: Key) -> ExecuteResult {
            self.note(format!("{key} up"))
        }
        fn mouse_down(&self, button: MouseButton) -> ExecuteResult {
            self.note(format!("{button} down"))
        }
        fn mouse_up(&self, button: MouseButton) -> ExecuteResult {
            self.note(format!("{button} up"))
        }
        fn mouse_move_to(&self, _: i32, _: i32) -> ExecuteResult {
            unreachable!("moved the mouse")
        }
        fn mouse_move_by(&self, _: i32, _: i32) -> ExecuteResult {
            unreachable!("moved the mouse")
        }
        fn scroll(&self, direction: ScrollDirection, amount: i32) -> ExecuteResult {
            self.note(format!("{direction} {amount}"))
        }
    }

    /// What pressing the action in the excerpt of the game's defaults sends,
    /// with the user's `<rebind>` if there is one.
    fn press(map: &str, action: &str, rebind: &str) -> KeyPress {
        let defaults = include_str!("../tests/fixtures/defaultProfile-excerpt.xml");
        let mut bindings = parse_default_profile(defaults).unwrap();
        let xml = format!(
            r#"<ActionMaps><actionmap name="{map}"><action name="{action}">{rebind}</action></actionmap></ActionMaps>"#
        );
        apply_overlay(&mut bindings, &parse_user_overlay(&xml).unwrap());
        let (_, action) = bindings.find_exact(map, action).unwrap();
        binding_to_press(action.executable_binding().unwrap(), action).unwrap()
    }

    fn sent(press: &KeyPress, phase: Phase) -> Recorder {
        let recorder = Recorder::default();
        send(&recorder, press, phase).unwrap();
        recorder
    }

    #[test]
    fn a_long_press_is_held_until_the_game_acts() {
        for (map, action, key, ms) in [
            (
                "spaceship_movement",
                "v_master_mode_cycle_long",
                "KeyB",
                250,
            ),
            ("spaceship_general", "v_self_destruct", "Backspace", 500),
        ] {
            let tap = sent(&press(map, action, ""), Phase::Tap);
            assert_eq!(tap.events(), [format!("{key} down"), format!("{key} up")]);
            let held = tap.before(1);
            assert!(held > Duration::from_millis(ms), "{action}: {held:?}");
        }
    }

    #[test]
    fn a_double_tap_presses_twice() {
        for (action, key) in [
            ("v_power_throttle_min", "F9"),
            ("v_power_throttle_max", "F10"),
        ] {
            let (down, up) = (&*format!("{key} down"), &*format!("{key} up"));
            let press = press("spaceship_power", action, "");
            let tap = sent(&press, Phase::Tap);
            assert_eq!(tap.events(), [down, up, down, up]);
            assert!((1..4).all(|i| tap.before(i) >= TAP_HOLD.min(TAP_GAP)));
            // Held: the second tap stays down until the button is released.
            assert_eq!(sent(&press, Phase::Down).events(), [down, up, down]);
            assert_eq!(sent(&press, Phase::Up).events(), [up]);
        }
    }

    #[test]
    fn a_quick_release_waits_for_its_double_tap() {
        let press = press("spaceship_power", "v_power_throttle_min", "");
        let recorder = Recorder::default();
        std::thread::scope(|s| {
            s.spawn(|| send(&recorder, &press, Phase::Down).unwrap());
            // Amid the first tap.
            while recorder.events().is_empty() {
                sleep(Duration::from_millis(1));
            }
            s.spawn(|| send(&recorder, &press, Phase::Up).unwrap());
        });
        assert_eq!(
            recorder.events(),
            ["F9 down", "F9 up", "F9 down", "F9 up"],
            "the key is up at the end"
        );
    }

    #[test]
    fn a_failure_leaves_no_key_down() {
        let rebind = r#"<rebind input="kb1_ralt+f1" activationMode="press"/>"#;
        let press = press("spaceship_movement", "v_master_mode_cycle_long", rebind);
        for fails in ["F1 down", "F1 up"] {
            let recorder = Recorder {
                fails: Some(fails),
                ..Default::default()
            };
            assert!(send(&recorder, &press, Phase::Tap).is_err());
            let events = recorder.events();
            assert_eq!(events.last().unwrap(), "AltRight up", "{fails}: {events:?}");
        }
    }

    #[test]
    fn a_plain_press_is_one_press_at_once() {
        let press = press("spaceship_power", "v_power_toggle", "");
        assert_eq!((press.combo.hold, press.taps), (None, 1));
        let tap = sent(&press, Phase::Tap);
        assert_eq!(tap.events(), ["KeyU down", "KeyU up"]);
    }

    #[test]
    fn a_rebind_with_its_own_mode_is_pressed_that_way() {
        let cycle = |rebind| press("spaceship_movement", "v_master_mode_cycle_long", rebind);
        let plain = cycle(r#"<rebind input="kb1_ralt+f1" activationMode="press"/>"#);
        assert_eq!((plain.combo.hold, plain.taps), (None, 1));
        let twice = cycle(r#"<rebind input="kb1_ralt+f1" activationMode="double_tap"/>"#);
        // The modifier stays down for both taps.
        assert_eq!(
            sent(&twice, Phase::Tap).events(),
            [
                "AltRight down",
                "F1 down",
                "F1 up",
                "F1 down",
                "F1 up",
                "AltRight up"
            ]
        );
    }

    #[test]
    fn a_scroll_has_no_up() {
        let action = action(None);
        let binding = parse_keys(Device::Mouse, "mwheel_up").unwrap();
        let press = binding_to_press(&binding, &action).unwrap();
        assert_eq!(sent(&press, Phase::Tap).events(), ["ScrollUp 1"]);
        assert!(sent(&press, Phase::Up).events().is_empty());
    }

    fn action(activation_mode: Option<ActivationMode>) -> GameAction {
        GameAction {
            name: "test".into(),
            label_key: "Test".into(),
            bindings: vec![],
            axis: false,
            activation_mode,
        }
    }

    fn combo(device: Device, keys: &str) -> Option<InputCombo> {
        let binding = parse_keys(device, keys).unwrap();
        binding_to_press(&binding, &action(None)).map(|p| p.combo)
    }

    #[test]
    fn map_common_keys() {
        assert_eq!(sc_key_to_key("f"), Some(Key::KeyF));
        assert_eq!(sc_key_to_key("space"), Some(Key::Space));
        assert_eq!(sc_key_to_key("f1"), Some(Key::F1));
        assert_eq!(sc_key_to_key("np_0"), Some(Key::Numpad0));
        assert_eq!(sc_key_to_key("lshift"), Some(Key::ShiftLeft));
        assert_eq!(sc_key_to_key("escape"), Some(Key::Escape));
        assert_eq!(sc_key_to_key("enter"), Some(Key::Enter));
    }

    #[test]
    fn map_mouse_buttons() {
        assert_eq!(
            sc_name_to_action("mouse1"),
            Some(Action::Mouse(MouseButton::Left))
        );
        assert_eq!(
            sc_name_to_action("mouse2"),
            Some(Action::Mouse(MouseButton::Right))
        );
        assert_eq!(
            sc_name_to_action("mouse3"),
            Some(Action::Mouse(MouseButton::Middle))
        );
        // Also works with stripped "button1" form
        assert_eq!(
            sc_name_to_action("button1"),
            Some(Action::Mouse(MouseButton::Left))
        );
    }

    #[test]
    fn map_scroll_wheel() {
        assert_eq!(
            sc_name_to_action("mwheel_up"),
            Some(Action::Scroll(ScrollDirection::Up, 1))
        );
        assert_eq!(
            sc_name_to_action("mwheel_down"),
            Some(Action::Scroll(ScrollDirection::Down, 1))
        );
    }

    #[test]
    fn a_mouse_button_may_be_bound_as_a_key() {
        assert_eq!(
            combo(Device::Keyboard, "mouse1"),
            Some(InputCombo::mouse(MouseButton::Left))
        );
    }

    #[test]
    fn a_stick_button_cannot_be_pressed() {
        assert_eq!(combo(Device::Joystick, "button1"), None);
    }

    #[test]
    fn modifiers_are_pressed_too() {
        assert_eq!(
            combo(Device::Keyboard, "lalt+f6"),
            Some(InputCombo::key(Key::F6).with(Modifiers::ALT_LEFT))
        );
        assert_eq!(
            combo(Device::Keyboard, "rctrl+ralt+end"),
            Some(InputCombo::key(Key::End).with(Modifiers::CONTROL_RIGHT | Modifiers::ALT_RIGHT))
        );
    }
}

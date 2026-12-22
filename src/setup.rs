//! The plugin's setup: turn on the game's telemetry, write a keybinding
//! profile, the plugin-wide face settings (default key style, label mode
//! and background, and how a Toggle shows its state), and whether to look for
//! updates. A step with nothing left to do is skipped, and files are only
//! written when the user picks it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use macrodeck_lib::prelude::*;
use sc_core::{Channel, Installation, user_cfg};
use tracing::{debug, info, warn};

use crate::actions::generate_binds::{self, Written};
use crate::binding;
use crate::faces::{
    BACKGROUND, BACKGROUND_ON, DEFAULT_BACKGROUND, DEFAULT_BACKGROUND_ON, DEFAULT_LABEL_MODE,
    DEFAULT_STYLE, Faces, LABEL_MODE, STYLE, TOGGLE_DIM, TOGGLE_LIT, TOGGLE_LOOK,
};
use crate::loader;
use crate::state::{Bindings, BindingsData, BindingsStatus, Installs};
use crate::updates;

const INSTALLATION: &str = "installation";
const TELEMETRY: &str = "telemetry";
const TELEMETRY_ON: &str = "telemetry-on";
const KEYS: &str = "keys";
const KEYS_WRITTEN: &str = "keys-written";
const FACES: &str = "faces";
const UPDATES: &str = "updates";

/// What to write now. Macro Deck stores every answer and fills it in the next
/// time, so finishing the setup sets both back to [`KEEP`].
const WRITE_TELEMETRY: &str = "write_telemetry";
const WRITE_KEYS: &str = "write_keys";
const KEEP: &str = "keep";
const WRITE: &str = "write";
const ALL: &str = "all";

#[derive(Default)]
pub struct Setup;

impl SetupFlow for Setup {
    fn start(&mut self, cx: &Context, _flow: &FlowContext) -> FlowResult {
        let installs = installs(cx);
        if installs.is_empty() {
            return FlowResult::step(installation_step());
        }
        FlowResult::step(telemetry_step(&without_telemetry(&installs)).unwrap_or_else(|| keys(cx)))
    }

    /// The user can go back, so every step is answered on its own.
    fn submit(
        &mut self,
        cx: &Context,
        step_id: &str,
        input: &FlowInput,
        flow: &FlowContext,
    ) -> FlowResult {
        match step_id {
            // Look again; without an installation only the faces are left.
            INSTALLATION if installs(cx).is_empty() => FlowResult::step(faces_step(cx)),
            INSTALLATION => self.start(cx, flow),
            TELEMETRY => submit_telemetry(cx, input.str(WRITE_TELEMETRY).unwrap_or(KEEP)),
            TELEMETRY_ON => FlowResult::step(keys(cx)),
            KEYS if input.str(WRITE_KEYS) == Some(WRITE) => submit_keys(cx),
            KEYS | KEYS_WRITTEN => FlowResult::step(faces_step(cx)),
            FACES => FlowResult::step(updates::setup_step(UPDATES)),
            _ => done(),
        }
    }
}

fn done() -> FlowResult {
    FlowResult::complete("Star Citizen")
        .with_value(WRITE_TELEMETRY, FlowValue::Plain(KEEP.into()))
        .with_value(WRITE_KEYS, FlowValue::Plain(KEEP.into()))
}

/// The installations found, looking for them when there are none yet.
fn installs(cx: &Context) -> Vec<Installation> {
    let known = cx.try_ext::<Installs>().map(|i| i.snapshot());
    if let Some(known) = known.as_ref().filter(|k| !k.installs.is_empty()) {
        return known.installs.clone();
    }
    let found = sc_core::sc_discovery::discover().unwrap_or_default();
    // Unless the loader is about to find them itself.
    if !found.is_empty() && known.is_some_and(|k| k.looked) {
        loader::spawn_reload(cx, true);
    }
    found
}

fn installation_step() -> FlowStep {
    FlowStep::new(INSTALLATION)
        .title("Star Citizen not found")
        .description(
            "The plugin finds the game through the RSI Launcher. Without it you can still set \
             up the button faces.",
        )
        .instruction("Start Star Citizen once from the RSI Launcher.")
        .instruction("Continue here to look again.")
}

/// Those whose `user.cfg` does not turn the telemetry on.
fn without_telemetry(installs: &[Installation]) -> Vec<&Installation> {
    let off = |install: &&Installation| {
        user_cfg::telemetry_on(install).map_or_else(
            |e| {
                warn!("user.cfg not read: {e}");
                true
            },
            |on| !on,
        )
    };
    installs.iter().filter(off).collect()
}

/// `None` when there is nothing left to turn on.
fn telemetry_step(off: &[&Installation]) -> Option<FlowStep> {
    let first = off.first()?;
    let names = names(off);
    let mut options = vec![(KEEP.to_string(), "Leave user.cfg as it is".to_string())];
    options.extend(off.iter().map(|install| {
        let name = install.channel.display_name();
        (name.to_string(), format!("Add the lines for {name}"))
    }));
    if off.len() > 1 {
        options.push((ALL.into(), format!("Add the lines for {names}")));
    }
    let mut step = FlowStep::new(TELEMETRY)
        .title("Turn on telemetry")
        .description(format!(
            "The game can tell the plugin about your ship, your money and your contract. That \
             fills the variables and lets Toggle buttons follow the game. It needs two lines in \
             the game's user.cfg, which are missing for {names}. The data stays on this computer.",
        ));
    for (label, (key, value)) in ["First line", "Second line"]
        .iter()
        .zip(user_cfg::TELEMETRY)
    {
        step = step.copy_value(*label, format!("{key} = {value}"));
    }
    Some(
        step.copy_value("File", first.user_cfg().display().to_string())
            .field(
                choice(
                    WRITE_TELEMETRY,
                    "Should the plugin add them?",
                    &options,
                    KEEP,
                )
                .description("Everything else in the file stays as it is."),
            ),
    )
}

fn submit_telemetry(cx: &Context, pick: &str) -> FlowResult {
    let installs = installs(cx);
    let off = without_telemetry(&installs);
    let picked: Vec<&Installation> = off
        .iter()
        .copied()
        .filter(|i| pick == ALL || pick == i.channel.display_name())
        .collect();
    if picked.is_empty() {
        return FlowResult::step(keys(cx));
    }
    for install in &picked {
        if let Err(e) = user_cfg::turn_on_telemetry(install) {
            warn!("user.cfg not written: {e}");
            let message = format!("{} could not be written: {e}", install.user_cfg().display());
            return match telemetry_step(&off) {
                Some(step) => FlowResult::error(step, message),
                None => FlowResult::step(keys(cx)),
            };
        }
        info!(
            channel = install.channel.display_name(),
            "telemetry turned on"
        );
    }
    FlowResult::step(
        FlowStep::new(TELEMETRY_ON)
            .title("Telemetry is on")
            .description(format!(
                "The two lines are in the user.cfg of {}. The game reads them when it starts, so \
                 restart it if it is running.",
                names(&picked)
            )),
    )
}

fn names(installs: &[&Installation]) -> String {
    let names: Vec<&str> = installs.iter().map(|i| i.channel.display_name()).collect();
    match names.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// The step about keys, or the next one when every action has a key.
fn keys(cx: &Context) -> FlowStep {
    let channel = cx
        .try_ext::<Installs>()
        .and_then(|i| i.snapshot().current().map(|i| i.channel));
    let bindings = cx.try_ext::<Bindings>().map(|b| b.snapshot());
    keys_step(channel, bindings.as_deref()).unwrap_or_else(|| faces_step(cx))
}

fn keys_step(channel: Option<Channel>, bindings: Option<&BindingsData>) -> Option<FlowStep> {
    let missing = match bindings?.loaded().map(|loaded| binding::counts(loaded)) {
        Some((_, 0)) => return None,
        Some((total, unbound)) => format!(
            "{unbound} of the {total} actions have no key{}.",
            channel.map_or(String::new(), |c| format!(" in {}", c.display_name()))
        ),
        None => "Many of the game's actions have no key at first.".into(),
    };
    Some(
        FlowStep::new(KEYS)
            .title("Give every action a key")
            .description(format!(
                "Buttons press the keys set in the game, so an action without one does nothing. \
                 {missing} The plugin can write a keybinding profile that gives a free key to \
                 each of them, and to those that only have a mouse button, and keeps your own \
                 bindings. You then load it in the game.",
            ))
            .field(
                choice(
                    WRITE_KEYS,
                    "Should the plugin write the profile?",
                    &[
                        (KEEP.into(), "Not now".into()),
                        (WRITE.into(), "Write the profile".into()),
                    ],
                    KEEP,
                )
                .description("The action Generate binds does the same at any time."),
            ),
    )
}

/// How long to wait for the bindings: reading them takes a few seconds, and
/// the host gives an answer 30.
const LOADING: Duration = Duration::from_secs(20);

fn submit_keys(cx: &Context) -> FlowResult {
    let start = Instant::now();
    let loading = || {
        let status = cx.try_ext::<Bindings>().map(|b| b.snapshot());
        status.is_some_and(|b| matches!(b.status, BindingsStatus::Loading))
    };
    while loading() && start.elapsed() < LOADING {
        std::thread::sleep(Duration::from_millis(100));
    }
    match generate_binds::write_default(cx) {
        Ok(Some(written)) => FlowResult::step(written_step(&written)),
        Ok(None) => FlowResult::step(faces_step(cx)),
        Err(e) => {
            warn!("keybinding profile: {e:#}");
            FlowResult::error(keys(cx), format!("{e:#}"))
        }
    }
}

fn written_step(written: &Written) -> FlowStep {
    FlowStep::new(KEYS_WRITTEN)
        .title("Load the profile in the game")
        .description(format!(
            "{} The keys work once the game has loaded the profile.",
            written.summary()
        ))
        .instruction("In the game, open Options and then Keybindings.")
        .instruction("Open Advanced Controls Customization.")
        .instruction_with_values(
            "Pick the profile under Control Profiles and load it for the keyboard and mouse.",
            &[("Profile", &written.name)],
        )
}

/// Whether the setup was pointed out since the plugin started.
static HINTED: AtomicBool = AtomicBool::new(false);

/// Point a new user to the setup, which Macro Deck does not open by itself.
/// Only while it was never saved and something basic is missing. Blocks.
pub fn hint(cx: &Context) {
    let (Some(installs), Some(bindings)) = (cx.try_ext::<Installs>(), cx.try_ext::<Bindings>())
    else {
        return;
    };
    let (installs, bindings) = (installs.snapshot(), bindings.snapshot());
    let (Some(install), Some(loaded)) = (installs.current(), bindings.loaded()) else {
        return;
    };
    let telemetry = user_cfg::telemetry_on(install).unwrap_or(true);
    let Some(message) = hint_text(telemetry, binding::counts(loaded)) else {
        return;
    };
    match cx.md().config_entries() {
        Ok(entries) if entries.is_empty() => {}
        Ok(_) => return,
        // No session yet; it is tried again when one opens.
        Err(e) => {
            debug!("setup not looked at: {}", e.message);
            return;
        }
    }
    if !HINTED.swap(true, Ordering::Relaxed)
        && let Err(e) = cx.md().notify("Star Citizen", message)
    {
        warn!("not notified: {}", e.message);
    }
}

/// The game's own defaults leave 4 in 10 actions without a key, a loaded
/// profile hardly any.
fn hint_text(telemetry: bool, (total, unbound): (usize, usize)) -> Option<&'static str> {
    match (telemetry, unbound * 3 > total) {
        (false, true) => Some(
            "Open the plugin's setup to turn on the game's telemetry and to give every action a key.",
        ),
        (false, false) => Some("Open the plugin's setup to turn on the game's telemetry."),
        (true, true) => Some("Open the plugin's setup to give every action a key."),
        (true, false) => None,
    }
}

/// The form, with the styles and label modes loaded right now.
fn faces_step(cx: &Context) -> FlowStep {
    let faces = cx.try_ext::<Faces>().map(|f| f.snapshot());
    let kit = faces.as_ref().map(|f| &f.kit);
    let styles: Vec<(String, String)> = kit
        .map(|k| {
            k.styles()
                .iter()
                .map(|s| (s.id.clone(), s.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    let modes: Vec<(String, String)> = kit
        .map(|k| {
            k.modes()
                .iter()
                .map(|m| (m.id.clone(), m.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    FlowStep::new(FACES)
        .title("Star Citizen button faces")
        .description(
            "Buttons show the SCK3 icon you pick for them, else their action's own icon from \
             the pack or its name, in the default style. Fonts, styles and label modes of your \
             own go into %APPDATA%\\icu.veelume.starcitizen (fonts, styles, labels).",
        )
        .field(choice(STYLE, "Default style", &styles, DEFAULT_STYLE))
        .field(choice(LABEL_MODE, "Default label mode", &modes, DEFAULT_LABEL_MODE))
        .field(
            Param::color(BACKGROUND, "Background")
                .default_value(DEFAULT_BACKGROUND)
                .description(
                    "Behind icons and rendered names alike. Empty lets each button's own background show.",
                ),
        )
        .field(
            Param::choice(
                TOGGLE_LOOK,
                "Toggle look",
                &[
                    (TOGGLE_DIM, "Off dimmed, on as usual"),
                    (TOGGLE_LIT, "On with its own background"),
                ],
            )
            .default_value(TOGGLE_DIM),
        )
        .field(
            Param::color(BACKGROUND_ON, "Background when on")
                .default_value(DEFAULT_BACKGROUND_ON)
                .description(
                    "For the look On with its own background: behind a Toggle button while its system is on.",
                ),
        )
}

fn choice(name: &str, label: &str, options: &[(String, String)], default: &str) -> Param {
    let borrowed: Vec<(&str, &str)> = options
        .iter()
        .map(|(v, l)| (v.as_str(), l.as_str()))
        .collect();
    Param::choice(name, label, &borrowed).default_value(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_names_what_is_missing() {
        assert_eq!(hint_text(true, (955, 77)), None);
        assert!(hint_text(true, (955, 516)).unwrap().contains("key"));
        assert!(hint_text(false, (955, 77)).unwrap().contains("telemetry"));
        let both = hint_text(false, (955, 516)).unwrap();
        assert!(both.contains("telemetry") && both.contains("key"));
    }

    #[test]
    fn finishing_never_leaves_a_write_answer_behind() {
        let FlowResult::Complete { values, .. } = done() else {
            panic!("not complete");
        };
        for key in [WRITE_TELEMETRY, WRITE_KEYS] {
            assert!(values.contains(&(key.into(), FlowValue::Plain(KEEP.into()))));
        }
    }
}

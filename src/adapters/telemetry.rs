//! Reads the game's telemetry stream and tells the host which variables
//! changed. The stream sends about 15 frames a second; the host is told at
//! most every [`LOOK`], about gauges every second look.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
use macrodeck_lib::prelude::*;
use sc_core::sc_discovery::discover_last_launched;
use sc_dossier::Error;
use sc_dossier::telemetry::{self as stream, Status};
use tracing::{debug, info, warn};

use crate::actions::toggle::{self, Toggle};
use crate::faces;
use crate::session::Session;
use crate::state::{Game, Installs};
use crate::systems;
use crate::telemetry::{self, Changes, Link, Telemetry};

/// The host polls its refresh requests four times a second.
const LOOK: Duration = Duration::from_millis(250);

pub struct TelemetryReader;

impl AdapterStatic for TelemetryReader {
    const NAME: &'static str = "starcitizen.telemetry";
}

impl Adapter for TelemetryReader {
    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn policy(&self) -> StartPolicy {
        StartPolicy::Eager
    }

    fn topics(&self) -> &'static [&'static str] {
        &[]
    }

    fn start(
        &self,
        cx: &Context,
        _bus: Arc<dyn Bus>,
        _inbox: Receiver<Arc<ErasedTopic>>,
    ) -> AdapterResult {
        let stopped = Arc::new(AtomicBool::new(false));
        // Not joined: it notices a stop within five seconds, by itself.
        let (reader_cx, reader_stopped) = (cx.clone(), stopped.clone());
        let passphrase_cx = cx.clone();
        let passphrase = move || game_passphrase(&passphrase_cx);
        stream::spawn(stream::DEFAULT_ADDR, passphrase, move |status| {
            if reader_stopped.load(Ordering::Relaxed) {
                return ControlFlow::Break(());
            }
            take(&reader_cx, status);
            ControlFlow::Continue(())
        })
        .map_err(|e| AdapterError::Init(format!("telemetry thread: {e}")))?;

        let (stop_tx, stop_rx) = bounded::<()>(1);
        let cx = cx.clone();
        let join = std::thread::Builder::new()
            .name("sc-telemetry-vars".into())
            .spawn(move || {
                announce_changes(&cx, &stop_rx);
                stopped.store(true, Ordering::Relaxed);
            })
            .map_err(|e| AdapterError::Init(format!("telemetry variables thread: {e}")))?;
        Ok(AdapterHandle::from_crossbeam(join, stop_tx))
    }
}

/// The passphrase 5.0 asks for, from the profile of the installation the
/// launcher started last, else of the selected one, else of any that has saved
/// one. Asked on every connect, so a switch of installation or a regenerated
/// passphrase is picked up. LIVE 4.10 ignores it.
fn game_passphrase(cx: &Context) -> Option<String> {
    let installs = cx.try_ext::<Installs>()?.snapshot();
    // It reads the launcher's log, so not on every try while the game is
    // closed.
    let running = cx.try_ext::<Game>().and_then(|g| g.running());
    let started = (running == Some(true)).then(discover_last_launched);
    let started = started.and_then(|found| {
        found
            .inspect_err(|e| debug!("last started installation unknown: {e}"))
            .ok()
    });
    started
        .iter()
        .chain(installs.current())
        .chain(installs.installs.iter())
        .find_map(|install| stream::passphrase(&install.root))
}

/// Why there is no stream, in words that help. Without a server at all the
/// game may also just not be up yet, or be closed. The game makes the
/// passphrase soon after its first start with telemetry and uses the one in
/// its profile on the next; the launcher's log names the profile to read.
fn problem(error: &Error) -> &'static str {
    match error {
        Error::TelemetryOff => {
            "The game's telemetry is switched off. Turn it on in the plugin's setup, then restart the game."
        }
        Error::TelemetryPassphrase => {
            "The telemetry passphrase in the game's profile is missing or out of date. If it stays that way, restart the game from the RSI Launcher."
        }
        _ => {
            "The game sends no telemetry yet. If it stays that way, turn it on in the plugin's setup and restart the game."
        }
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Keep what the stream reports.
fn take(cx: &Context, status: Status) {
    let Some(telemetry) = cx.try_ext::<Telemetry>() else {
        return;
    };
    let (link, frame, reason) = match status {
        Status::Frame(frame) => (Link::Live, Some(frame), None),
        Status::Connected | Status::Idle => (Link::Idle, None, None),
        Status::Unavailable(e) => (Link::Off, None, Some(e)),
        _ => (Link::Off, None, None),
    };
    if let Some(session) = cx.try_ext::<Session>() {
        match &frame {
            Some(frame) => session.frame(
                unix_ms(),
                frame.actor.as_ref().map(|actor| actor.uec_balance),
            ),
            None if link == Link::Off => session.ended(),
            None => {}
        }
    }
    let why = reason.as_ref().map_or("", problem);
    if telemetry.set(link, frame, why) != link {
        // Why it is off matters on 5.0: the stream needs user.cfg and the
        // passphrase, and says which one is missing.
        match &reason {
            Some(e @ (Error::TelemetryOff | Error::TelemetryPassphrase)) => {
                warn!(link = link.id(), "telemetry: {e}")
            }
            _ => info!(link = link.id(), "telemetry"),
        }
    }
}

fn announce_changes(cx: &Context, stop: &Receiver<()>) {
    let mut changes = Changes::new();
    let mut gauges = false;
    let mut last = None;
    let mut situation = None;
    while let Err(RecvTimeoutError::Timeout) = stop.recv_timeout(LOOK) {
        let Some(telemetry) = cx.try_ext::<Telemetry>() else {
            continue;
        };
        let data = telemetry.snapshot();
        gauges = !gauges;
        // A gauge left out of one look is caught by the next.
        if last.as_ref().is_some_and(|l| Arc::ptr_eq(l, &data)) && !gauges {
            continue;
        }
        // Another seat has its own remembered states, also where no variable
        // changes: getting into a ground vehicle, which sends no state.
        let moved = last.as_ref().is_some_and(|l| l.seat != data.seat);
        last = Some(data);
        let changed = changes.since_last(cx, gauges);
        if !changed.is_empty() {
            // Fails harmlessly without a session: the host reads every
            // variable when one opens.
            let _ = cx.md().refresh_variables(&changed);
        }
        let system = systems::any_changed(&changed);
        if system {
            debug!(?changed, "system state changed");
            toggle::note_states(cx);
        }
        // Whether a state is available at all changes with it.
        let now = telemetry::situation(cx);
        let elsewhere = situation.replace(now) != Some(now);
        if system || moved || elsewhere {
            faces::refresh_states(cx, &[Toggle::ID]);
        }
    }
}

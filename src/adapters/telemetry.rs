//! Reads the game's telemetry stream and tells the host which variables
//! changed. The stream sends about 15 frames a second; the host is told at
//! most every [`LOOK`], about gauges every second look.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
use macrodeck_lib::prelude::*;
use sc_dossier::telemetry::{self, Status};
use tracing::{info, warn};

use crate::actions::toggle::Toggle;
use crate::faces;
use crate::state::Installs;
use crate::systems;
use crate::telemetry::{Changes, Link, Telemetry};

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
        telemetry::spawn(telemetry::DEFAULT_ADDR, passphrase, move |status| {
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

/// The passphrase 5.0 asks for, from the profile of the selected installation,
/// else of any other one that has saved one. Asked on every connect, so a
/// switch of installation or a regenerated passphrase is picked up. LIVE 4.10
/// ignores it.
fn game_passphrase(cx: &Context) -> Option<String> {
    let installs = cx.try_ext::<Installs>()?.snapshot();
    let selected = installs.current();
    selected
        .into_iter()
        .chain(installs.installs.iter())
        .find_map(|install| telemetry::passphrase(&install.root))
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
    if telemetry.set(link, frame) != link {
        // Why it is off matters on 5.0: the stream needs user.cfg and the
        // passphrase, and says which one is missing.
        match &reason {
            Some(
                e @ (sc_dossier::Error::TelemetryOff | sc_dossier::Error::TelemetryPassphrase),
            ) => warn!(link = link.id(), "telemetry: {e}"),
            _ => info!(link = link.id(), "telemetry"),
        }
    }
}

fn announce_changes(cx: &Context, stop: &Receiver<()>) {
    let mut changes = Changes::new();
    let mut gauges = false;
    let mut last = None;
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
        last = Some(data);
        let changed = changes.since_last(cx, gauges);
        if !changed.is_empty() {
            // Fails harmlessly without a session: the host reads every
            // variable when one opens.
            let _ = cx.md().refresh_variables(&changed);
            if systems::any_changed(&changed) {
                info!(?changed, "system state changed");
                faces::refresh_states(cx, &[Toggle::ID]);
            }
        }
    }
}

//! Finds installations and loads the selected one's bindings, on a thread of
//! its own (reading `Data.p4k` takes seconds).

use std::sync::Mutex;

use macrodeck_lib::prelude::*;
use sc_core::Installation;
use tracing::{info, warn};

use crate::state::{Bindings, BindingsStatus, Game, InstallState, Installs};

/// One load at a time; a request made meanwhile runs after it.
static LOADING: Mutex<()> = Mutex::new(());

/// Reload in the background. `rediscover` reads the launcher data again
/// first; without it the selected installation's bindings are reloaded.
pub fn spawn_reload(cx: &Context, rediscover: bool) {
    let cx = cx.clone();
    let spawned = std::thread::Builder::new()
        .name("sc-loader".into())
        .spawn(move || reload(&cx, rediscover));
    if let Err(e) = spawned {
        warn!("could not start the loader: {e}");
    }
}

fn reload(cx: &Context, rediscover: bool) {
    let _one_at_a_time = LOADING.lock().unwrap_or_else(|e| e.into_inner());
    let (Some(installs), Some(bindings)) = (cx.try_ext::<Installs>(), cx.try_ext::<Bindings>())
    else {
        return;
    };

    if rediscover || installs.snapshot().installs.is_empty() {
        match sc_core::sc_discovery::discover() {
            Ok(found) => {
                info!(count = found.len(), "installations found");
                installs.replace(found, None);
            }
            Err(e) => {
                warn!("no installations: {e}");
                installs.replace(Vec::new(), Some(e.to_string()));
            }
        }
    }

    let snapshot = installs.snapshot();
    let Some(install) = snapshot.current() else {
        bindings.set(BindingsStatus::NotLoaded);
        refresh(cx);
        return;
    };
    if let Some(waiting) = held_back(cx, install) {
        bindings.set(waiting);
        refresh(cx);
        return;
    }
    bindings.set(BindingsStatus::Loading);
    refresh(cx);

    let loaded = sc_core::load(install);
    // A patch can start during the read, which is then worth nothing.
    let status = match (held_back(cx, install), loaded) {
        (Some(waiting), _) => waiting,
        (None, Ok(loaded)) => BindingsStatus::Loaded(loaded.into()),
        (None, Err(e)) => {
            warn!("loading bindings failed: {e:#}");
            BindingsStatus::Failed(format!("{e:#}"))
        }
    };
    bindings.set(status);
    refresh(cx);
}

/// Note what the launcher says about `install`; the status to set when its
/// files must not be read now. Without a readable launcher log they are read.
fn held_back(cx: &Context, install: &Installation) -> Option<BindingsStatus> {
    let state = InstallState::of(install);
    if let Some(game) = cx.try_ext::<Game>() {
        game.set_install_state(state.clone());
    }
    let state = state.filter(InstallState::blocks_reading)?;
    info!(state = state.id(), "bindings wait for the launcher");
    Some(BindingsStatus::Waiting(state.waiting_reason().into()))
}

/// Ask the host to read the variables and fetch the icons again. Fails
/// harmlessly while no session is open: the host reads them when one opens.
fn refresh(cx: &Context) {
    let _ = cx.md().refresh_variables(&[]);
    crate::faces::invalidate(cx);
}

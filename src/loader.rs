//! Finds installations and loads the selected one's bindings, on a thread of
//! its own (reading `Data.p4k` takes seconds).

use std::sync::{Mutex, MutexGuard, PoisonError};

use macrodeck_lib::prelude::*;
use sc_core::load::{overlay_stamp, read_user_overlay};
use sc_core::{Channel, Installation};
use tracing::{debug, info, warn};

use crate::background::spawn;
use crate::state::{Bindings, BindingsStatus, Game, InstallState, Installs};

/// One load at a time; a request made meanwhile runs after it.
static LOADING: Mutex<()> = Mutex::new(());
/// Held for the moment the selection or the bindings change, so a load that
/// ends just after a switch does not hand its bindings to the new selection.
static CHANGING: Mutex<()> = Mutex::new(());

fn lock(mutex: &'static Mutex<()>) -> MutexGuard<'static, ()> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reload in the background. `rediscover` reads the launcher data again
/// first; without it the selected installation's bindings are reloaded.
pub fn spawn_reload(cx: &Context, rediscover: bool) {
    spawn(cx, "sc-loader", move |cx| reload(cx, rediscover));
}

/// Use the installation of `channel`, or the next one, from now on: remember
/// it and load its bindings in the background. False when it is not installed.
pub fn switch_installation(cx: &Context, channel: Option<Channel>) -> bool {
    let (Some(installs), Some(bindings)) = (cx.try_ext::<Installs>(), cx.try_ext::<Bindings>())
    else {
        return false;
    };
    if !choose(&installs, &bindings, channel) {
        return false;
    }
    spawn(cx, "sc-loader", move |cx| {
        installs.save_choice();
        reload(cx, false);
    });
    true
}

/// Select the installation of `channel`, or the next one, and take the
/// bindings of the one before away.
fn choose(installs: &Installs, bindings: &Bindings, channel: Option<Channel>) -> bool {
    let _changing = lock(&CHANGING);
    let known = installs.snapshot();
    let Some(position) = channel.map_or_else(|| known.next(), |c| known.position(c)) else {
        return false;
    };
    bindings.set(BindingsStatus::Loading);
    installs.choose(position);
    true
}

/// Set how the bindings of `install` stand, unless another installation was
/// selected meanwhile: that one's own load follows. Whether it was set.
fn publish(
    installs: &Installs,
    bindings: &Bindings,
    install: &Installation,
    status: BindingsStatus,
) -> bool {
    let _changing = lock(&CHANGING);
    let selected = installs.snapshot().current() == Some(install);
    if selected {
        bindings.set(status);
    }
    selected
}

/// Point to the setup in the background if a new user needs it: once the
/// bindings are loaded and a session is open, whichever comes last.
pub fn spawn_hint(cx: &Context) {
    spawn(cx, "sc-setup-hint", crate::setup::hint);
}

fn reload(cx: &Context, rediscover: bool) {
    let _one_at_a_time = lock(&LOADING);
    let (Some(installs), Some(bindings)) = (cx.try_ext::<Installs>(), cx.try_ext::<Bindings>())
    else {
        return;
    };

    if rediscover || installs.snapshot().installs.is_empty() {
        let (found, error) = match sc_core::sc_discovery::discover() {
            Ok(found) => {
                info!(count = found.len(), "installations found");
                (found, None)
            }
            Err(e) => {
                warn!("no installations: {e}");
                (Vec::new(), Some(e.to_string()))
            }
        };
        let _changing = lock(&CHANGING);
        // Another installation may be selected afterwards.
        bindings.set(BindingsStatus::Loading);
        installs.replace(found, error);
    }

    let snapshot = installs.snapshot();
    let Some(install) = snapshot.current() else {
        bindings.set(BindingsStatus::NotLoaded);
        refresh(cx);
        return;
    };
    if let Some(waiting) = held_back(cx, install) {
        publish(&installs, &bindings, install, waiting);
        refresh(cx);
        return;
    }
    publish(&installs, &bindings, install, BindingsStatus::Loading);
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
    publish(&installs, &bindings, install, status);
    refresh(cx);
    crate::setup::hint(cx);
}

/// Whether the user's `actionmaps.xml` is not the one the loaded bindings were
/// read with.
pub fn user_binds_changed(cx: &Context) -> bool {
    let (Some(installs), Some(bindings)) = (cx.try_ext::<Installs>(), cx.try_ext::<Bindings>())
    else {
        return false;
    };
    let (installs, bindings) = (installs.snapshot(), bindings.snapshot());
    match (installs.current(), bindings.loaded()) {
        (Some(install), Some(loaded)) => overlay_stamp(install) != loaded.overlay_stamp,
        _ => false,
    }
}

/// Load again after the user changed bindings in the game. What is loaded
/// stays in use until the new bindings are ready, and when they cannot be
/// read (the game may still be writing): the next look tries again. Blocks.
pub fn reload_user_binds(cx: &Context) {
    let _one_at_a_time = lock(&LOADING);
    // A load that just finished may have read them already.
    if !user_binds_changed(cx) {
        return;
    }
    let (Some(installs), Some(bindings)) = (cx.try_ext::<Installs>(), cx.try_ext::<Bindings>())
    else {
        return;
    };
    let snapshot = installs.snapshot();
    let Some(install) = snapshot.current() else {
        return;
    };
    // Cheap, and fails on a half-written file before the archive is opened.
    if let Err(e) = read_user_overlay(install) {
        debug!("changed bindings not readable yet: {e:#}");
        return;
    }
    if held_back(cx, install).is_some() {
        return;
    }
    match sc_core::load(install) {
        Ok(loaded) => {
            let overrides = loaded.user_overrides.len();
            let loaded = BindingsStatus::Loaded(loaded.into());
            if publish(&installs, &bindings, install, loaded) {
                info!(overrides, "bindings changed in the game, loaded again");
                refresh(cx);
            }
        }
        Err(e) => warn!("changed bindings not loaded: {e:#}"),
    }
}

/// Why the installation's files must not be read now, if so.
pub fn why_not_readable(cx: &Context, install: &Installation) -> Option<String> {
    match held_back(cx, install)? {
        BindingsStatus::Waiting(why) => Some(why),
        _ => None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_install as install;

    #[test]
    fn a_switch_never_leaves_the_bindings_of_another_installation() {
        let (installs, bindings) = (Installs::default(), Bindings::default());
        assert!(!choose(&installs, &bindings, None), "nothing is installed");
        assert_eq!(bindings.snapshot().status_id(), "not_loaded");
        let (live, ptu) = (install(Channel::Live), install(Channel::Ptu));
        installs.replace(vec![live.clone(), ptu.clone()], None);
        let loaded = || BindingsStatus::Loaded(Default::default());
        assert!(publish(&installs, &bindings, &live, loaded()));

        assert!(!choose(&installs, &bindings, Some(Channel::Eptu)));
        assert_eq!(bindings.snapshot().status_id(), "loaded", "still LIVE");
        assert!(choose(&installs, &bindings, Some(Channel::Ptu)));
        assert_eq!(bindings.snapshot().status_id(), "loading");
        // A load of LIVE that ends only now.
        assert!(!publish(&installs, &bindings, &live, loaded()));
        assert_eq!(bindings.snapshot().status_id(), "loading");
        assert!(publish(&installs, &bindings, &ptu, loaded()));

        assert!(choose(&installs, &bindings, None));
        assert_eq!(installs.snapshot().current(), Some(&live));
    }
}

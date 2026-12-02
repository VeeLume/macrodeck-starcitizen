//! Watches what the plugin is not told about: whether the game runs, whether
//! the user changed bindings in it, and whether the launcher is patching the
//! selected installation.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
use macrodeck_lib::prelude::*;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tracing::info;

use crate::loader;
use crate::state::{Bindings, BindingsStatus, Game, InstallState, Installs};

/// How often the process list and the user's binding file are looked at.
const TICK: Duration = Duration::from_secs(5);
/// Every how many ticks the launcher's log and store are read.
const INSTALL_TICKS: u32 = 6;

pub struct GameWatch;

impl AdapterStatic for GameWatch {
    const NAME: &'static str = "starcitizen.game-watch";
}

impl Adapter for GameWatch {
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
        let (stop_tx, stop_rx) = bounded::<()>(1);
        let cx = cx.clone();
        let join = std::thread::Builder::new()
            .name("sc-game-watch".into())
            .spawn(move || {
                let mut ticks = 0;
                loop {
                    check_game(&cx);
                    if loader::user_binds_changed(&cx) {
                        loader::reload_user_binds(&cx);
                    }
                    // The loader looks at the installation when it starts.
                    ticks += 1;
                    if ticks == INSTALL_TICKS {
                        ticks = 0;
                        check_install(&cx);
                    }
                    match stop_rx.recv_timeout(TICK) {
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => break,
                    }
                }
            })
            .map_err(|e| AdapterError::Init(format!("game watch thread: {e}")))?;
        Ok(AdapterHandle::from_crossbeam(join, stop_tx))
    }
}

fn check_game(cx: &Context) {
    let Some(game) = cx.try_ext::<Game>() else {
        return;
    };
    let running = game_running();
    if game.set_running(running) {
        info!(running, "game");
        let _ = cx.md().refresh_variables(&["running"]);
    }
}

/// Follow the launcher: once a patch that held the bindings back (or made the
/// loaded ones old) is done, load them again.
fn check_install(cx: &Context) {
    let (Some(game), Some(installs), Some(bindings)) = (
        cx.try_ext::<Game>(),
        cx.try_ext::<Installs>(),
        cx.try_ext::<Bindings>(),
    ) else {
        return;
    };
    let snapshot = installs.snapshot();
    let Some(install) = snapshot.current() else {
        return;
    };
    let blocks =
        |state: &Option<InstallState>| state.as_ref().is_some_and(InstallState::blocks_reading);
    let was_blocked = blocks(&game.install_state());
    let now = InstallState::of(install);
    let blocked = blocks(&now);
    if game.set_install_state(now.clone()) {
        info!(state = now.as_ref().map(InstallState::id), "installation");
        let _ = cx.md().refresh_variables(&["install-state"]);
    }
    let waiting = matches!(bindings.snapshot().status, BindingsStatus::Waiting(_));
    if !blocked && (waiting || was_blocked) {
        loader::spawn_reload(cx, true);
    }
}

/// Whether `StarCitizen.exe` or its bootstrapper runs. Reads the process
/// list. The same rule as Starlume's check.
fn game_running() -> bool {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::OnlyIfNotSet),
    );
    system.processes().values().any(|p| {
        let name = p.name();
        (name.eq_ignore_ascii_case("StarCitizen.exe")
            || name.eq_ignore_ascii_case("StarCitizen_Launcher.exe"))
            && !is_shader_cache_build(p.cmd())
    })
}

/// The launcher's shader pre-compile: the game binary with `-PSOCacheGen`,
/// while only the launcher is open.
fn is_shader_cache_build(cmd: &[OsString]) -> bool {
    cmd.iter()
        .skip(1)
        .any(|a| a.to_string_lossy().eq_ignore_ascii_case("-PSOCacheGen"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_pre_compile_is_not_the_game() {
        let cmd = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(is_shader_cache_build(&cmd(&["SC.exe", "-PSOCacheGen"])));
        assert!(is_shader_cache_build(&cmd(&["SC.exe", "-psocachegen"])));
        assert!(!is_shader_cache_build(&cmd(&["SC.exe", "-other"])));
        // An unreadable command line counts as the game.
        assert!(!is_shader_cache_build(&[]));
    }
}

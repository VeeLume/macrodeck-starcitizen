//! Whether a key sent now reaches the game. Windows gives keys to the active
//! window, and drops them without an error when that belongs to a program with
//! higher rights: sending succeeds either way.

use macrodeck_lib::prelude::*;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::Owned;

use crate::adapters::game_watch::GAME_EXE;
use crate::binding::FireError;

/// Why a key would not reach the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    /// Another window is active, or none.
    NotActive,
    /// The game runs as administrator, the plugin does not.
    Elevated,
}

impl From<Obstacle> for FireError {
    fn from(obstacle: Obstacle) -> Self {
        match obstacle {
            Obstacle::NotActive => FireError::new(
                ActionError::NotConnected,
                "Nothing was sent, because Star Citizen is not the active window. Click into the \
                 game, then press the button on your deck.",
            ),
            Obstacle::Elevated => FireError::new(
                ActionError::PermissionDenied,
                "Nothing was sent, because Star Citizen runs as administrator and Windows blocks \
                 the key. Quit Macro Deck and start it as administrator too.",
            ),
        }
    }
}

/// What is in the way of a key sent now, if anything.
pub fn obstacle() -> Option<Obstacle> {
    let Some(pid) = active_process() else {
        return Some(Obstacle::NotActive);
    };
    let level = integrity(pid);
    if level.is_none() {
        tracing::debug!("the rights of the active program cannot be read");
    }
    judge(
        process_name(pid).as_deref(),
        level,
        integrity(std::process::id()),
    )
}

/// Judges the active program by its name and its integrity level against the
/// plugin's `own`. What cannot be read is no obstacle: the key may arrive.
fn judge(name: Option<&str>, level: Option<u32>, own: Option<u32>) -> Option<Obstacle> {
    if name.is_some_and(|name| !name.eq_ignore_ascii_case(GAME_EXE)) {
        return Some(Obstacle::NotActive);
    }
    let elevated = matches!((level, own), (Some(level), Some(own)) if level > own);
    elevated.then_some(Obstacle::Elevated)
}

/// The process of the active window.
fn active_process() -> Option<u32> {
    let mut pid = 0;
    // SAFETY: `pid` outlives the call; a window that is gone leaves it 0.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// The file name of a process. From the process list, which also names those
/// that cannot be opened.
fn process_name(pid: u32) -> Option<String> {
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    Some(system.process(pid)?.name().to_string_lossy().into_owned())
}

/// The integrity level of a process: 0x2000 for a normal one, 0x3000 as
/// administrator. `None` where Windows does not tell.
fn integrity(pid: u32) -> Option<u32> {
    // SAFETY: the handles are owned and closed. The buffer is as large as
    // Windows asked for and aligned for the label, whose SID lies within it.
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut token = HANDLE::default();
        OpenProcessToken(*process, TOKEN_QUERY, &mut token).ok()?;
        let token = Owned::new(token);

        let mut size = 0;
        // Fails, and says how much room the label needs.
        let _ = GetTokenInformation(*token, TokenIntegrityLevel, None, 0, &mut size);
        if (size as usize) < size_of::<TOKEN_MANDATORY_LABEL>() {
            return None;
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
        let data = buffer.as_mut_ptr().cast();
        GetTokenInformation(*token, TokenIntegrityLevel, Some(data), size, &mut size).ok()?;
        let sid = (*data.cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = (*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, last.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: Option<u32> = Some(0x2000);
    const ADMIN: Option<u32> = Some(0x3000);

    #[test]
    fn only_the_game_gets_keys() {
        assert_eq!(judge(Some("StarCitizen.exe"), NORMAL, NORMAL), None);
        assert_eq!(judge(Some("starcitizen.EXE"), NORMAL, NORMAL), None);
        for other in [
            "MacroDeck.exe",
            "RSI Launcher.exe",
            "StarCitizen_Launcher.exe",
        ] {
            let found = judge(Some(other), NORMAL, NORMAL);
            assert_eq!(found, Some(Obstacle::NotActive), "{other}");
        }
    }

    #[test]
    fn an_elevated_game_needs_an_elevated_plugin() {
        let game = Some("StarCitizen.exe");
        assert_eq!(judge(game, ADMIN, NORMAL), Some(Obstacle::Elevated));
        assert_eq!(judge(game, ADMIN, ADMIN), None);
        assert_eq!(judge(game, NORMAL, ADMIN), None);
        // Another window comes first: rights do not matter then.
        let other = judge(Some("Taskmgr.exe"), ADMIN, NORMAL);
        assert_eq!(other, Some(Obstacle::NotActive));
    }

    #[test]
    fn what_cannot_be_read_does_not_stop_a_press() {
        let game = Some("StarCitizen.exe");
        assert_eq!(judge(game, None, NORMAL), None);
        assert_eq!(judge(game, ADMIN, None), None);
        assert_eq!(judge(None, None, NORMAL), None);
    }

    #[test]
    fn windows_tells_about_this_process() {
        let me = std::process::id();
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy();
        assert_eq!(process_name(me).as_deref(), Some(&*name));
        assert!(integrity(me).is_some_and(|level| level >= 0x1000));
        // The idle process: nobody may open it.
        assert_eq!(integrity(0), None);
    }

    /// Prints what the check sees of the active window for ten seconds, to try
    /// it on real windows: `cargo test probe_focus -- --ignored --nocapture`.
    #[test]
    #[ignore = "looks at the active window"]
    fn probe_focus() {
        for _ in 0..10 {
            let start = std::time::Instant::now();
            let found = obstacle();
            let took = start.elapsed();
            let pid = active_process();
            let name = pid.and_then(process_name);
            let level = pid.and_then(integrity);
            eprintln!("{name:?} level={level:x?} obstacle={found:?} in {took:?}");
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}

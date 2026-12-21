//! What the plugin holds between host calls: the installations it found, the
//! bindings of the selected one, and what the game watch saw. Actions and
//! variables answer from here; the loader and the game watch write.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use arc_swap::ArcSwap;
use sc_core::sc_discovery::{PatchState, Unsettled};
use sc_core::{Channel, Installation, LoadedBindings};
use tracing::warn;

use crate::user_file;

/// The discovered installations and which one is in use.
#[derive(Debug, Clone, Default)]
pub struct InstallsData {
    /// Sorted by channel priority (LIVE first).
    pub installs: Vec<Installation>,
    pub selected: usize,
    /// The channel the user chose last, also while it is not installed.
    pub chosen: Option<Channel>,
    /// Whether discovery ran; without it an empty list says nothing yet.
    pub looked: bool,
    /// Why discovery found nothing, when it failed.
    pub error: Option<String>,
}

impl InstallsData {
    pub fn current(&self) -> Option<&Installation> {
        self.installs.get(self.selected)
    }

    /// Where `channel` is in the list, if it is installed.
    pub fn position(&self, channel: Channel) -> Option<usize> {
        self.installs.iter().position(|i| i.channel == channel)
    }

    /// The installation after the selected one, wrapping around.
    pub fn next(&self) -> Option<usize> {
        (!self.installs.is_empty()).then(|| (self.selected + 1) % self.installs.len())
    }
}

/// Only the loader changes these, together with the bindings.
#[derive(Default)]
pub struct Installs {
    data: ArcSwap<InstallsData>,
    /// Where the chosen channel is kept.
    file: Option<PathBuf>,
    /// One save at a time.
    saving: Mutex<()>,
}

impl Installs {
    /// Nothing found yet, with the choice last saved to `file`.
    pub fn load(file: Option<PathBuf>) -> Self {
        let chosen = file.as_deref().and_then(user_file::read);
        Self {
            data: ArcSwap::from_pointee(InstallsData {
                chosen,
                ..InstallsData::default()
            }),
            file,
            saving: Mutex::default(),
        }
    }

    pub fn snapshot(&self) -> Arc<InstallsData> {
        self.data.load_full()
    }

    /// Replace the list. Selects the channel the user chose, else the one
    /// selected so far, else the first. A choice that is not installed right
    /// now is kept for when it is again.
    pub fn replace(&self, installs: Vec<Installation>, error: Option<String>) {
        let before = self.snapshot();
        let mut data = InstallsData {
            installs,
            selected: 0,
            chosen: before.chosen,
            looked: true,
            error,
        };
        let so_far = before.current().map(|i| i.channel);
        data.selected = [before.chosen, so_far]
            .into_iter()
            .flatten()
            .find_map(|channel| data.position(channel))
            .unwrap_or(0);
        self.data.store(Arc::new(data));
    }

    /// Select the installation at `position`, as the user chose.
    pub fn choose(&self, position: usize) {
        let mut data = (*self.snapshot()).clone();
        data.selected = position;
        data.chosen = data.current().map(|i| i.channel);
        self.data.store(Arc::new(data));
    }

    /// Keep the choice for the next start.
    pub fn save_choice(&self) {
        let Some(file) = &self.file else { return };
        let _one_at_a_time = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        // Read here, so the last of several saves has the last choice.
        if let Some(channel) = self.snapshot().chosen
            && let Err(e) = user_file::write(file, &channel)
        {
            warn!("the chosen installation is not remembered: {e}");
        }
    }
}

/// What toggles last set, where no telemetry tells: by group, and for a
/// vehicle's systems by seat too (the Toggle action makes the keys).
#[derive(Default)]
pub struct Remembered(Mutex<HashMap<String, bool>>);

impl Remembered {
    pub fn get(&self, key: &str) -> Option<bool> {
        let states = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        states.get(key).copied()
    }

    pub fn set(&self, key: String, on: bool) {
        let mut states = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        states.insert(key, on);
    }
}

/// Where the bindings of the selected installation stand.
#[derive(Debug, Clone, Default)]
pub enum BindingsStatus {
    #[default]
    NotLoaded,
    Loading,
    /// Not read because the launcher has the files; the game watch loads them
    /// once it is done. Says why.
    Waiting(String),
    Loaded(Arc<LoadedBindings>),
    Failed(String),
}

/// The bindings of the selected installation, never of another one: the
/// loader marks them `Loading` before it switches.
#[derive(Debug, Clone, Default)]
pub struct BindingsData {
    pub status: BindingsStatus,
}

impl BindingsData {
    pub fn loaded(&self) -> Option<&Arc<LoadedBindings>> {
        match &self.status {
            BindingsStatus::Loaded(b) => Some(b),
            _ => None,
        }
    }

    /// The value of `sc_bindings_status`.
    pub fn status_id(&self) -> &'static str {
        match &self.status {
            BindingsStatus::NotLoaded => "not_loaded",
            BindingsStatus::Loading => "loading",
            BindingsStatus::Waiting(_) => "waiting",
            BindingsStatus::Loaded(_) => "loaded",
            BindingsStatus::Failed(_) => "failed",
        }
    }

    /// Why loading failed or waits; empty when neither.
    pub fn error(&self) -> &str {
        match &self.status {
            BindingsStatus::Failed(e) | BindingsStatus::Waiting(e) => e,
            _ => "",
        }
    }

    /// A sentence for the user when there is nothing to use yet.
    pub fn unavailable_reason(&self) -> String {
        match &self.status {
            BindingsStatus::NotLoaded => "Star Citizen bindings are not loaded. Launch a channel once from the RSI Launcher so it can be found.".into(),
            BindingsStatus::Loading => "Star Citizen bindings are still loading.".into(),
            BindingsStatus::Waiting(why) => why.clone(),
            BindingsStatus::Failed(e) => format!("Star Citizen bindings could not be loaded: {e}"),
            BindingsStatus::Loaded(_) => String::new(),
        }
    }
}

#[derive(Default)]
pub struct Bindings(ArcSwap<BindingsData>);

impl Bindings {
    pub fn snapshot(&self) -> Arc<BindingsData> {
        self.0.load_full()
    }

    pub fn set(&self, status: BindingsStatus) {
        self.0.store(Arc::new(BindingsData { status }));
    }
}

/// What the launcher says about the selected installation's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallState {
    Ready,
    /// An install, update or verify is running (or paused).
    Patching,
    /// A run stopped partway: the files may be a mix of two builds.
    Incomplete,
    /// The launcher recorded another build than the one on disk, e.g. after a
    /// folder was renamed between channels. Readable, but due for an update.
    OtherBuild,
}

impl InstallState {
    /// `None` when the launcher's log cannot be read.
    pub fn of(install: &Installation) -> Option<Self> {
        match install.patch_state() {
            Ok(state) => Some(Self::from_patch(&state)),
            Err(e) => {
                tracing::debug!("patch state unknown: {e}");
                None
            }
        }
    }

    fn from_patch(state: &PatchState) -> Self {
        match state {
            PatchState::Settled => Self::Ready,
            PatchState::Patching(_) => Self::Patching,
            PatchState::Unsettled(Unsettled::NotTheRecordedBuild { .. }) => Self::OtherBuild,
            // Unfinished, or a verdict this plugin does not know: the files
            // are not to be trusted.
            _ => Self::Incomplete,
        }
    }

    /// The value of `sc_install_state`.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Patching => "patching",
            Self::Incomplete | Self::OtherBuild => "needs_repair",
        }
    }

    /// Whether `Data.p4k` must not be read now.
    pub fn blocks_reading(&self) -> bool {
        matches!(self, Self::Patching | Self::Incomplete)
    }

    /// Why the bindings wait.
    pub fn waiting_reason(&self) -> &'static str {
        match self {
            Self::Patching => "The RSI Launcher is updating this installation.",
            _ => "The last update did not finish. Verify the installation in the RSI Launcher.",
        }
    }
}

/// What was last seen of the game; `None` is "not known".
#[derive(Default)]
pub struct Game {
    running: ArcSwap<Option<bool>>,
    install: ArcSwap<Option<InstallState>>,
}

impl Game {
    pub fn running(&self) -> Option<bool> {
        **self.running.load()
    }

    /// True when this is news.
    pub fn set_running(&self, running: bool) -> bool {
        *self.running.swap(Arc::new(Some(running))) != Some(running)
    }

    pub fn install_state(&self) -> Option<InstallState> {
        (**self.install.load()).clone()
    }

    /// True when this is news.
    pub fn set_install_state(&self, state: Option<InstallState>) -> bool {
        *self.install.swap(Arc::new(state.clone())) != state
    }
}

/// An installation for tests; there are no files behind it.
#[cfg(test)]
pub fn test_install(channel: Channel) -> Installation {
    Installation {
        channel,
        root: channel.install_dir_name().into(),
        manifest: sc_core::sc_discovery::BuildManifest {
            version: "5.0.1.2".into(),
            branch: String::new(),
            build_id: "1".into(),
            changelist: None,
        },
        launcher_version_label: None,
        platform_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::test_install as install;
    use super::*;

    fn current(installs: &Installs) -> Option<Channel> {
        installs.snapshot().current().map(|i| i.channel)
    }

    #[test]
    fn the_chosen_channel_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("sc-channel-{}", std::process::id()));
        let file = dir.join("channel.json");
        let both = || vec![install(Channel::Live), install(Channel::Ptu)];

        let installs = Installs::load(Some(file.clone()));
        installs.replace(both(), None);
        assert_eq!(current(&installs), Some(Channel::Live));
        installs.save_choice();
        assert!(!file.exists(), "nothing was chosen");
        installs.choose(installs.snapshot().next().unwrap());
        installs.save_choice();

        let again = Installs::load(Some(file.clone()));
        // Not installed right now: the first, and the choice stays.
        again.replace(vec![install(Channel::Live)], None);
        assert_eq!(current(&again), Some(Channel::Live));
        again.save_choice();
        again.replace(both(), None);
        assert_eq!(current(&again), Some(Channel::Ptu));

        let third = Installs::load(Some(file.clone()));
        third.replace(both(), None);
        assert_eq!(current(&third), Some(Channel::Ptu));
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(Installs::load(Some(file)).snapshot().chosen, None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_a_choice_the_selection_stays_put() {
        let installs = Installs::default();
        assert_eq!(installs.snapshot().next(), None);
        installs.replace(vec![install(Channel::Ptu)], None);
        installs.replace(vec![install(Channel::Live), install(Channel::Ptu)], None);
        assert_eq!(current(&installs), Some(Channel::Ptu));
        assert_eq!(installs.snapshot().next(), Some(0), "wraps around");
    }

    #[test]
    fn only_files_the_launcher_has_block_reading() {
        assert!(!InstallState::Ready.blocks_reading());
        assert!(InstallState::Patching.blocks_reading());
        assert!(InstallState::Incomplete.blocks_reading());
        assert!(!InstallState::OtherBuild.blocks_reading());
        let renamed = PatchState::Unsettled(Unsettled::NotTheRecordedBuild {
            recorded: 2,
            on_disk: 1,
        });
        assert_eq!(InstallState::from_patch(&renamed), InstallState::OtherBuild);
        assert_eq!(
            InstallState::from_patch(&PatchState::Settled),
            InstallState::Ready
        );
    }

    #[test]
    fn game_reports_only_news() {
        let game = Game::default();
        assert_eq!(game.running(), None);
        assert!(game.set_running(false));
        assert!(!game.set_running(false));
        assert!(game.set_running(true));
        assert!(!game.set_install_state(None));
        assert!(game.set_install_state(Some(InstallState::Patching)));
        assert!(!game.set_install_state(Some(InstallState::Patching)));
    }

    #[test]
    fn a_waiting_load_says_why() {
        let data = BindingsData {
            status: BindingsStatus::Waiting("patching".into()),
        };
        assert_eq!(data.status_id(), "waiting");
        assert_eq!(data.error(), "patching");
        assert_eq!(data.unavailable_reason(), "patching");
        assert_eq!(BindingsData::default().error(), "");
    }
}

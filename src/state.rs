//! What the plugin holds between host calls: the installations it found and
//! the bindings of the selected one. Actions and variables answer from here;
//! only the loader writes.

use std::sync::Arc;

use arc_swap::ArcSwap;
use sc_core::{Channel, Installation, LoadedBindings};

/// The discovered installations and which one is in use.
#[derive(Debug, Clone, Default)]
pub struct InstallsData {
    /// Sorted by channel priority (LIVE first).
    pub installs: Vec<Installation>,
    pub selected: usize,
    /// Why discovery found nothing, when it failed.
    pub error: Option<String>,
}

impl InstallsData {
    pub fn current(&self) -> Option<&Installation> {
        self.installs.get(self.selected)
    }
}

#[derive(Default)]
pub struct Installs(ArcSwap<InstallsData>);

impl Installs {
    pub fn snapshot(&self) -> Arc<InstallsData> {
        self.0.load_full()
    }

    /// Replace the list, keeping the selected channel when it is still there.
    pub fn replace(&self, installs: Vec<Installation>, error: Option<String>) {
        let keep = self.snapshot().current().map(|i| i.channel);
        let selected = keep
            .and_then(|c| installs.iter().position(|i| i.channel == c))
            .unwrap_or(0);
        self.0.store(Arc::new(InstallsData {
            installs,
            selected,
            error,
        }));
    }

    /// Select `channel`. False when it is not installed.
    pub fn select(&self, channel: Channel) -> bool {
        let mut data = (*self.snapshot()).clone();
        match data.installs.iter().position(|i| i.channel == channel) {
            Some(pos) => {
                data.selected = pos;
                self.0.store(Arc::new(data));
                true
            }
            None => false,
        }
    }

    /// Select the next installation, wrapping around. The new selection.
    pub fn select_next(&self) -> Option<Channel> {
        let mut data = (*self.snapshot()).clone();
        if data.installs.is_empty() {
            return None;
        }
        data.selected = (data.selected + 1) % data.installs.len();
        let channel = data.current().map(|i| i.channel);
        self.0.store(Arc::new(data));
        channel
    }
}

/// Where the bindings of the selected installation stand.
#[derive(Debug, Clone, Default)]
pub enum BindingsStatus {
    #[default]
    NotLoaded,
    Loading,
    Loaded(Arc<LoadedBindings>),
    Failed(String),
}

/// The bindings of the selected installation; the loader marks them
/// `Loading` before it switches to another one.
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

    /// A sentence for the user when there is nothing to use yet.
    pub fn unavailable_reason(&self) -> String {
        match &self.status {
            BindingsStatus::NotLoaded => "Star Citizen bindings are not loaded. Launch a channel once from the RSI Launcher so it can be found.".into(),
            BindingsStatus::Loading => "Star Citizen bindings are still loading.".into(),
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

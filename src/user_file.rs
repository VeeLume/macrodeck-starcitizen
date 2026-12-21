//! The small files the plugin keeps for itself in the user's folder.

use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tracing::debug;

/// What was last written to `file`; `None` when it is not there or not
/// readable.
pub fn read<T: DeserializeOwned>(file: &Path) -> Option<T> {
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&text)
        .inspect_err(|e| debug!("{} ignored: {e}", file.display()))
        .ok()
}

/// Written beside and renamed, so a crash leaves the old one.
pub fn write<T: Serialize>(file: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = file.with_extension("json.new");
    std::fs::write(&new, serde_json::to_vec(value)?)?;
    std::fs::rename(new, file)
}

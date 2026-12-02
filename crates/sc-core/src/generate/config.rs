//! The user's `generator.toml`: what the bind generator may use. The same file
//! the Stream Deck plugin reads.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::AutofillConfig;

/// Partial overlay of [`AutofillConfig`]. Every field is optional — only fields
/// present in the TOML file override the defaults.
#[derive(Debug, Default, Deserialize)]
struct AutofillConfigToml {
    candidate_keys: Option<Vec<String>>,
    candidate_modifiers: Option<Vec<String>>,
    deny_combos: Option<HashSet<String>>,
    skip_maps: Option<HashSet<String>>,
    category_groups: Option<Vec<Vec<String>>>,
    category_overrides: Option<HashMap<String, String>>,
    auto_detect_deny_modifiers: Option<bool>,
}

impl AutofillConfigToml {
    /// Merge present fields into `base`, leaving absent fields untouched.
    fn merge_into(self, base: &mut AutofillConfig) {
        if let Some(v) = self.candidate_keys {
            base.candidate_keys = v;
        }
        if let Some(v) = self.candidate_modifiers {
            base.candidate_modifiers = v;
        }
        if let Some(v) = self.deny_combos {
            base.deny_combos = v;
        }
        if let Some(v) = self.skip_maps {
            base.skip_maps = v;
        }
        if let Some(v) = self.category_groups {
            base.category_groups = v;
        }
        if let Some(v) = self.category_overrides {
            base.category_overrides = v;
        }
        if let Some(v) = self.auto_detect_deny_modifiers {
            base.auto_detect_deny_modifiers = v;
        }
    }
}

/// The settings in `<user_dir>/generator.toml` over the defaults. A missing
/// file is the defaults; a broken one is an error, so it is not ignored.
pub fn load(user_dir: &Path) -> Result<AutofillConfig> {
    let path = user_dir.join("generator.toml");
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(AutofillConfig::default()),
        Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
    };
    let overlay: AutofillConfigToml =
        toml::from_str(&content).with_context(|| format!("in {}", path.display()))?;
    let mut config = AutofillConfig::default();
    overlay.merge_into(&mut config);
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_overrides_only_what_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let defaults = AutofillConfig::default();
        assert_eq!(
            load(dir.path()).unwrap().candidate_keys,
            defaults.candidate_keys
        );
        std::fs::write(
            dir.path().join("generator.toml"),
            "candidate_keys = [\"f1\"]\n",
        )
        .unwrap();
        let config = load(dir.path()).unwrap();
        assert_eq!(config.candidate_keys, ["f1"]);
        assert_eq!(config.candidate_modifiers, defaults.candidate_modifiers);
        std::fs::write(dir.path().join("generator.toml"), "candidate_keys = [1]").unwrap();
        assert!(load(dir.path()).is_err());
    }
}

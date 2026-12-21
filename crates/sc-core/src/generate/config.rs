//! The user's `generator.toml`: what the bind generator may use. The Stream
//! Deck plugin reads the same file, and wrote it with all its defaults.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::AutofillConfig;
use crate::input::normalize;

/// The default `category_groups` before 5.0's seats were taken into account. The
/// Stream Deck plugin wrote them into every `generator.toml`, so a file that
/// has exactly these was not changed by the user.
const OLD_CATEGORY_GROUPS: &[&[&str]] = &[
    &[
        "@ui_CCSpaceFlight",
        "@ui_CGLightControllerDesc",
        "@ui_CCSeatGeneral",
        "@ui_CG_MFDs",
        "@ui_CGUIGeneral",
        "@ui_CGOpticalTracking",
        "@ui_CGInteraction",
    ],
    &[
        "@ui_CCVehicle",
        "@ui_CGLightControllerDesc",
        "@ui_CG_MFDs",
        "@ui_CGUIGeneral",
        "@ui_CGOpticalTracking",
        "@ui_CGInteraction",
    ],
    &[
        "@ui_CCTurrets",
        "@ui_CGUIGeneral",
        "@ui_CGOpticalTracking",
        "@ui_CGInteraction",
    ],
    &[
        "@ui_CCFPS",
        "@ui_CCEVA",
        "@ui_CGUIGeneral",
        "@ui_CGOpticalTracking",
        "@ui_CGInteraction",
    ],
    &["@ui_Map", "@ui_CGUIGeneral"],
    &["@ui_CGEASpectator", "@ui_CGUIGeneral"],
    &["@ui_CCCamera", "@ui_CGUIGeneral"],
];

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
            base.candidate_keys = v.iter().map(|key| normalize(key)).collect();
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
        if let Some(v) = self.category_groups
            && v != OLD_CATEGORY_GROUPS
        {
            base.category_groups = v;
        }
        // Over the defaults, so that a file from before one was added has it.
        if let Some(v) = self.category_overrides {
            base.category_overrides.extend(v);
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

    /// What the Stream Deck plugin wrote is no choice of the user's.
    #[test]
    fn the_old_default_groups_do_not_replace_the_new() {
        let dir = tempfile::tempdir().unwrap();
        let write = |groups: &[&[&str]]| {
            let text = format!(
                "category_groups = {groups:?}\n[category_overrides]\nvehicle_mfd = \"@ui_CG_MFDs\"\n"
            );
            std::fs::write(dir.path().join("generator.toml"), text).unwrap();
            load(dir.path()).unwrap()
        };
        let defaults = AutofillConfig::default();
        let old = write(OLD_CATEGORY_GROUPS);
        assert_eq!(old.category_groups, defaults.category_groups);
        assert_eq!(old.category_overrides, defaults.category_overrides);

        let changed = write(&OLD_CATEGORY_GROUPS[..6]);
        assert_eq!(changed.category_groups, OLD_CATEGORY_GROUPS[..6]);
    }
}

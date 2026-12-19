//! Write a keybinding profile that gives every action without a key one, for
//! the user to import in the game.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use macrodeck_lib::prelude::*;
use sc_core::generate::{AutofillConfig, config, generate_bindings, move_rebinds, render_xml};
use sc_core::{Installation, LoadedBindings};
use serde_json::{Map, Value};
use tracing::{info, warn};

use crate::faces::installation_face;
use crate::loader;
use crate::state::{Bindings, Installs};

#[derive(ActionSettings, ActionParams)]
struct GenerateSettings {
    #[param(
        label = "Profile name",
        required,
        description = "The name in the game and of the file, e.g. icu-veelume-starcitizen"
    )]
    profile_name: String,
    #[param(
        label = "Output folder",
        folder,
        description = "Empty: the mappings folder of the installation in use"
    )]
    output_folder: String,
    #[param(
        label = "Ignore my own bindings",
        toggle,
        description = "Start from the game's defaults. The profile then does not contain your bindings."
    )]
    #[setting(default = false)]
    ignore_user_binds: bool,
}

#[derive(Default)]
pub struct GenerateBinds;

impl ActionStatic for GenerateBinds {
    const ID: &'static str = "generate-binds";
}

impl Action for GenerateBinds {
    fn id(&self) -> &str {
        Self::ID
    }

    fn definition(&self) -> ActionDefinition {
        ActionDefinition::new("Generate binds")
            .description(
                "Writes a profile with a free key for every action that has none. Import it in \
                 the game's keybinding settings.",
            )
            .risk(RiskCategory::Files)
            .params::<GenerateSettings>()
            .provides_icon()
    }

    /// Channel, version and how many actions there are.
    fn icon(&self, cx: &Context, _parameters: &Map<String, Value>) -> Option<IconSnapshot> {
        Some(installation_face(cx, true)?.snapshot())
    }

    fn icon_content(
        &self,
        cx: &Context,
        _parameters: &Map<String, Value>,
        version: &str,
    ) -> Option<IconContent> {
        installation_face(cx, true)?.content(cx, version)
    }

    fn execute(&self, cx: &Context, req: &ExecuteRequest) -> ActionResult {
        let settings: GenerateSettings = req.settings().parse();
        let (Some(installs), Some(bindings)) = (cx.try_ext::<Installs>(), cx.try_ext::<Bindings>())
        else {
            return ActionResult::failed("The plugin is not set up.");
        };
        let (installs, bindings) = (installs.snapshot(), bindings.snapshot());
        let (Some(install), Some(loaded)) = (installs.current(), bindings.loaded()) else {
            return ActionResult::failed_with(
                ActionError::NotConnected,
                bindings.unavailable_reason(),
            );
        };
        // No default on purpose: this writes into the game's folder, so a run
        // nobody configured (a conformance test does that) must not.
        let name = settings.profile_name.trim();
        if name.is_empty() {
            return ActionResult::failed_with(
                ActionError::InvalidParameter,
                "Enter a profile name.",
            );
        }
        if !is_file_name(name) {
            return ActionResult::failed_with(
                ActionError::InvalidParameter,
                "The profile name may hold letters, digits, spaces, - and _ only.",
            );
        }
        match run(cx, install, loaded, name, &settings) {
            Ok(message) => {
                info!("{message}");
                if let Err(e) = cx.md().notify("Star Citizen", message) {
                    warn!("not notified: {}", e.message);
                }
                ActionResult::Success
            }
            Err(e) => {
                warn!("generate binds: {e:#}");
                ActionResult::failed(format!("{e:#}"))
            }
        }
    }
}

/// Generate and write; a sentence about the outcome.
fn run(
    cx: &Context,
    install: &Installation,
    loaded: &LoadedBindings,
    name: &str,
    settings: &GenerateSettings,
) -> Result<String> {
    let mut config = match crate::faces::user_dir() {
        Some(dir) => config::load(&dir)?,
        None => AutofillConfig::default(),
    };
    config.profile_name = name.to_string();

    let defaults;
    let moved;
    let (bindings, overrides) = if settings.ignore_user_binds {
        if let Some(why) = loader::why_not_readable(cx, install) {
            anyhow::bail!(why);
        }
        defaults = sc_core::load_defaults(install)?.0;
        (&defaults, &[][..])
    } else {
        // A rebind of an action the game moved keeps its key in the new map.
        moved = move_rebinds(&loaded.bindings, &loaded.user_overrides);
        (&moved.0, moved.1.as_slice())
    };

    let result = generate_bindings(bindings, overrides, &config);
    for s in &result.skipped {
        warn!(map = s.action_map, action = s.action_name, "no free key");
    }
    let (count, skipped) = (result.generated.len(), result.skipped.len());
    if count == 0 && skipped == 0 {
        return Ok("Every action already has a key; no profile written.".into());
    }
    let xml = render_xml(&result.generated, overrides, &config.profile_name);

    let folder = match settings.output_folder.trim() {
        "" => install.root.join("user/client/0/Controls/Mappings"),
        folder => PathBuf::from(folder),
    };
    let path = folder.join(format!("{}.xml", config.profile_name));
    let kept = write_keeping_old(&path, &xml)?;

    let mut message = format!("{count} new bindings in {}.xml.", config.profile_name);
    if skipped > 0 {
        message.push_str(&format!(" No free key for {skipped} actions."));
    }
    if kept {
        message.push_str(" The previous file is kept as .bak.");
    }
    message.push_str(" Import it in the game's keybinding settings.");
    Ok(message)
}

/// Write `path` in one step. Whether a previous file was there; it is kept
/// next to it with `.bak` added.
fn write_keeping_old(path: &Path, content: &str) -> Result<bool> {
    let with_suffix = |suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).with_context(|| format!("create {}", folder.display()))?;
    }
    let new = with_suffix(".new");
    std::fs::write(&new, content).with_context(|| format!("write {}", new.display()))?;
    let kept = path.exists();
    if kept {
        let old = with_suffix(".bak");
        std::fs::copy(path, &old).with_context(|| format!("keep {}", old.display()))?;
    }
    std::fs::rename(&new, path).with_context(|| format!("write {}", path.display()))?;
    Ok(kept)
}

/// A plain name: it becomes a file name and the profile's name in the game.
fn is_file_name(name: &str) -> bool {
    name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_name_cannot_leave_the_folder() {
        assert!(is_file_name("icu-veelume-starcitizen"));
        assert!(is_file_name("My binds_2"));
        for bad in ["..", "a/b", "a\\b", "c:", "a.xml", "a\"b", &"x".repeat(65)] {
            assert!(!is_file_name(bad), "{bad}");
        }
    }

    #[test]
    fn writing_keeps_the_previous_file() {
        let dir = std::env::temp_dir().join(format!("sc-generate-{}", std::process::id()));
        let path = dir.join("sub").join("p.xml");
        assert!(!write_keeping_old(&path, "one").unwrap());
        assert!(write_keeping_old(&path, "two").unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        let old = dir.join("sub").join("p.xml.bak");
        assert_eq!(std::fs::read_to_string(old).unwrap(), "one");
        assert!(!dir.join("sub").join("p.xml.new").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

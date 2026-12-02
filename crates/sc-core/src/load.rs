//! Load one installation's keybindings: `defaultProfile.xml` and `global.ini`
//! out of `Data.p4k` (through holotable's `AssetSource`), with the user's
//! `actionmaps.xml` applied on top.

use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::{Context, Result};
use sc_discovery::Installation;
use sc_extract::{AssetSource, LocaleMap};
use svarog_cryxml::CryXml;
use tracing::{debug, info};

use crate::model::ParsedBindings;
use crate::overlay::{UserOverride, apply_overlay, parse_user_overlay};
use crate::parser::parse_default_profile;

const DEFAULT_PROFILE: &str = "Data/Libs/Config/defaultProfile.xml";
const GLOBAL_INI: &str = "Data/Localization/english/global.ini";

/// One installation's bindings, ready to execute and display.
#[derive(Debug, Clone, Default)]
pub struct LoadedBindings {
    /// Defaults with the user's overrides applied.
    pub bindings: ParsedBindings,
    /// The user's overrides as read, kept for generating a profile that
    /// preserves them.
    pub user_overrides: Vec<UserOverride>,
    /// The texts the labels resolve against.
    pub locale: LocaleMap,
    /// The user's file as it was when it was read.
    pub overlay_stamp: Option<OverlayStamp>,
}

/// Tells two versions of the user's `actionmaps.xml` apart: when it was
/// written, and its size. `None` in its place: there is no file.
pub type OverlayStamp = (SystemTime, u64);

/// The stamp of the user's file right now.
pub fn overlay_stamp(install: &Installation) -> Option<OverlayStamp> {
    let meta = std::fs::metadata(user_overlay_path(install)).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The user's changes as they are on disk; empty without a file. An error
/// also means "being written right now".
pub fn read_user_overlay(install: &Installation) -> Result<Vec<UserOverride>> {
    let overlay = user_overlay_path(install);
    if !overlay.exists() {
        debug!(path = %overlay.display(), "no user overrides");
        return Ok(Vec::new());
    }
    let xml =
        std::fs::read_to_string(&overlay).with_context(|| format!("read {}", overlay.display()))?;
    parse_user_overlay(&xml)
}

/// Where the game keeps the user's binding changes.
pub fn user_overlay_path(install: &Installation) -> PathBuf {
    install
        .root
        .join("user/client/0/Profiles/default/actionmaps.xml")
}

/// Load the bindings of `install`. Opens `Data.p4k` once.
pub fn load(install: &Installation) -> Result<LoadedBindings> {
    let (mut bindings, locale) = load_defaults(install)?;
    // The stamp first: a change during the read is then seen as one.
    let overlay_stamp = overlay_stamp(install);
    let user_overrides = read_user_overlay(install)?;
    debug!(count = user_overrides.len(), "applying user overrides");
    apply_overlay(&mut bindings, &user_overrides);

    Ok(LoadedBindings {
        bindings,
        user_overrides,
        locale,
        overlay_stamp,
    })
}

/// The bindings of `install` as shipped, without the user's changes.
pub fn load_defaults(install: &Installation) -> Result<(ParsedBindings, LocaleMap)> {
    let p4k = install.data_p4k();
    info!(path = %p4k.display(), "loading bindings");

    let assets = AssetSource::open(&p4k).with_context(|| format!("open {}", p4k.display()))?;
    let profile = assets
        .read(DEFAULT_PROFILE)
        .context("read defaultProfile.xml")?;
    let profile = to_text_xml(&profile).context("decode defaultProfile.xml")?;
    let ini = assets.read(GLOBAL_INI).context("read global.ini")?;
    drop(assets);

    let locale = LocaleMap::parse(&ini).context("parse global.ini")?;
    let bindings = parse_default_profile(&profile)?;
    info!(
        maps = bindings.map_count(),
        actions = bindings.action_count(),
        texts = locale.len(),
        "parsed defaults"
    );
    Ok((bindings, locale))
}

/// Text XML from bytes that may be CryXmlB.
fn to_text_xml(bytes: &[u8]) -> Result<String> {
    if CryXml::is_cryxml(bytes) {
        let doc = CryXml::parse(bytes).context("parse CryXmlB")?;
        doc.to_xml_string().context("convert CryXmlB to XML")
    } else {
        String::from_utf8(bytes.to_vec()).context("not UTF-8")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_user_file_has_another_stamp() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("build_manifest.id"), r#"{"Data":{}}"#).unwrap();
        let install = Installation::from_parts(sc_discovery::Channel::Live, dir.path()).unwrap();
        assert_eq!(overlay_stamp(&install), None);
        assert!(read_user_overlay(&install).unwrap().is_empty());

        let path = user_overlay_path(&install);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "<ActionMaps>").unwrap();
        let half = overlay_stamp(&install);
        assert!(half.is_some());
        assert!(read_user_overlay(&install).is_err(), "half written");

        std::fs::write(&path, "<ActionMaps></ActionMaps>").unwrap();
        assert_ne!(overlay_stamp(&install), half);
        assert!(read_user_overlay(&install).unwrap().is_empty());
    }

    /// Against the installed LIVE build, when there is one.
    #[test]
    fn loads_an_installed_build() {
        let Ok(installs) = sc_discovery::discover() else {
            eprintln!("skipped: no launcher data");
            return;
        };
        let Some(install) = installs.first() else {
            eprintln!("skipped: no installation");
            return;
        };
        let loaded = load(install).expect("load bindings");
        assert!(loaded.bindings.map_count() > 10);
        assert!(loaded.bindings.action_count() > 100);
        assert!(!loaded.locale.is_empty());
        let (map, action) = loaded
            .bindings
            .find("spaceship_general", "v_toggle_landing_system")
            .or_else(|| {
                loaded
                    .bindings
                    .action_maps
                    .first()
                    .and_then(|m| m.actions.first().map(|a| (m, a)))
            })
            .expect("an action");
        eprintln!(
            "{} / {} = {:?}",
            crate::labels::map_label(map, &loaded.locale),
            crate::labels::action_label(action, &loaded.locale),
            action
                .executable_binding()
                .map(crate::labels::format_binding)
        );
    }
}

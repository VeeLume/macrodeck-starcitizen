//! Load one installation's keybindings: `defaultProfile.xml` and `global.ini`
//! out of `Data.p4k` (through holotable's `AssetSource`), with the user's
//! `actionmaps.xml` applied on top.

use std::path::PathBuf;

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
}

/// Where the game keeps the user's binding changes.
pub fn user_overlay_path(install: &Installation) -> PathBuf {
    install
        .root
        .join("user/client/0/Profiles/default/actionmaps.xml")
}

/// Load the bindings of `install`. Opens `Data.p4k` once.
pub fn load(install: &Installation) -> Result<LoadedBindings> {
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
    let mut bindings = parse_default_profile(&profile)?;
    info!(
        maps = bindings.map_count(),
        actions = bindings.action_count(),
        texts = locale.len(),
        "parsed defaults"
    );

    let overlay = user_overlay_path(install);
    let user_overrides = if overlay.exists() {
        let xml = std::fs::read_to_string(&overlay)
            .with_context(|| format!("read {}", overlay.display()))?;
        let overrides = parse_user_overlay(&xml)?;
        debug!(count = overrides.len(), "applying user overrides");
        apply_overlay(&mut bindings, &overrides);
        overrides
    } else {
        debug!(path = %overlay.display(), "no user overrides");
        Vec::new()
    };

    Ok(LoadedBindings {
        bindings,
        user_overrides,
        locale,
    })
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

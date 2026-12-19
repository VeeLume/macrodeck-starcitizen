//! The bundled SCK3 icon pack: which icons fit a game action, how each is
//! decorated, and the pictures themselves.
//!
//! [`table`] is embedded (`assets/sck3-faces.json`, written by
//! `tools/sck3-icons/merge2.py`). The pictures are in the pack file the plugin
//! ships (`icon-packs/sck3.macroDeckIconPack`, also Macro Deck's library copy),
//! read with [`IconPack`]. They carry no frame, glow or ornament: [`Decor`]
//! says what to draw around them.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result};
use serde::Deserialize;

use super::decor::Decor;

/// The key the plugin's manifest bundles the pack under.
pub const PACK_KEY: &str = "sck3";

/// The faces table: per icon its decor, per game action its icons and text.
#[derive(Debug, Deserialize)]
pub struct FaceTable {
    icons: HashMap<String, Decor>,
    actions: HashMap<String, ActionFaces>,
}

/// The faces fitting one game action (`map::action`), best first.
#[derive(Debug, Clone, Deserialize)]
pub struct ActionFaces {
    /// Pictures of the action.
    pub icons: Vec<String>,
    /// Pictures of its on state, for a toggle that is on.
    pub on: Vec<String>,
    /// What the pack draws as text for it, if anything.
    pub text: Option<TextFace>,
    /// Which the button shows unless the user picks: [`DefaultFace`].
    pub default: DefaultFace,
}

/// A text the plugin renders in the pack's look.
#[derive(Debug, Clone, Deserialize)]
pub struct TextFace {
    /// Lines split by `\n`; a word in square brackets is boxed.
    pub text: String,
    #[serde(flatten)]
    pub decor: Decor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DefaultFace {
    Icon,
    Text,
}

static TABLE: LazyLock<FaceTable> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/sck3-faces.json"))
        .expect("the bundled faces table parses")
});

/// The embedded faces table.
pub fn table() -> &'static FaceTable {
    &TABLE
}

impl FaceTable {
    /// The decor the plugin draws around the bundled icon `name`; `None` for
    /// an icon not in the pack.
    pub fn icon(&self, name: &str) -> Option<&Decor> {
        self.icons.get(name)
    }

    /// The bundled icon named `name`, as a `'static` name.
    pub fn icon_name(&self, name: &str) -> Option<&str> {
        self.icons.get_key_value(name).map(|(k, _)| k.as_str())
    }

    /// Every bundled icon's name, sorted.
    pub fn icon_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.icons.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }

    /// The faces of the game action `map::action`, else of the map a game
    /// update moved it from: the table was made before 5.0.
    pub fn action(&self, map: &str, action: &str) -> Option<&ActionFaces> {
        self.actions.get(&format!("{map}::{action}")).or_else(|| {
            crate::model::MOVED_ACTIONS
                .iter()
                .filter(|(_, to)| *to == map)
                .find_map(|(from, _)| self.actions.get(&format!("{from}::{action}")))
        })
    }
}

/// The pictures of an icon pack file (`.macroDeckIconPack`): a zip with
/// `pack.json` and `icons/<id>/master.<ext>`.
pub struct IconPack {
    archive: Mutex<zip::ZipArchive<Cursor<Vec<u8>>>>,
    /// Icon name to its file in the archive.
    files: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackManifest {
    icons: Vec<PackIcon>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackIcon {
    id: String,
    name: String,
}

impl IconPack {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).context("open the icon pack")?;
        let manifest: PackManifest = {
            let mut text = String::new();
            archive
                .by_name("pack.json")
                .context("the icon pack has no pack.json")?
                .read_to_string(&mut text)?;
            serde_json::from_str(&text).context("parse pack.json")?
        };
        let names: Vec<String> = archive.file_names().map(str::to_string).collect();
        let files = manifest
            .icons
            .into_iter()
            .filter_map(|icon| {
                let prefix = format!("icons/{}/master.", icon.id);
                let file = names.iter().find(|n| n.starts_with(&prefix))?.clone();
                Some((icon.name, file))
            })
            .collect();
        Ok(Self {
            archive: Mutex::new(archive),
            files,
        })
    }

    /// How many icons the pack has.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The picture of the icon `name`, as stored (WebP for the SCK3 pack).
    pub fn picture(&self, name: &str) -> Result<Vec<u8>> {
        let file = self
            .files
            .get(name)
            .with_context(|| format!("no icon {name} in the pack"))?;
        let mut archive = self.archive.lock().unwrap_or_else(|e| e.into_inner());
        let mut bytes = Vec::new();
        archive.by_name(file)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::decor::{Frame, Look, Ornament};
    use super::*;

    #[test]
    fn the_table_knows_icons_and_actions() {
        let t = table();
        assert_eq!(t.icon_names().len(), 403);
        let gear = t.action("spaceship_movement", "v_toggle_landing_system");
        let gear = gear.expect("the landing gear has faces");
        assert!(!gear.icons.is_empty());
        for name in gear.icons.iter().chain(&gear.on) {
            assert!(t.icon(name).is_some(), "{name} is bundled");
        }
        let comms = t.icon("nav.comms").unwrap();
        assert_eq!(
            (comms.frame, comms.ornament, comms.look),
            (Frame::Full, Ornament::Diagonals, Look::Highlight)
        );
        // From SCK3 v3.0: 4.0.1 dropped it.
        let lamp = t
            .action("seat_general", "v_light_amplification_toggle")
            .unwrap();
        assert_eq!(lamp.icons, ["seat.light-amplification"]);
        // Moved there in 5.0; the table still has them by the old map.
        let doors = t.action("seat_general", "v_toggle_all_doors");
        assert_eq!(
            doors.map(|d| &d.icons),
            t.action("spaceship_general", "v_toggle_all_doors")
                .map(|d| &d.icons)
        );
        assert!(doors.is_some());
    }

    #[test]
    fn the_bundled_pack_has_every_table_icon() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bundle/icon-packs")
            .join(format!("{PACK_KEY}.macroDeckIconPack"));
        let pack = IconPack::open(&path).unwrap();
        assert_eq!(pack.len(), table().icon_names().len());
        for name in table().icon_names() {
            assert!(pack.files.contains_key(name), "{name} in the pack");
        }
        let picture = pack.picture("nav.comms").unwrap();
        let img = image::load_from_memory(&picture).unwrap();
        assert_eq!((img.width(), img.height()), (288, 288));
    }
}

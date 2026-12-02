//! Button faces: the plugin-wide face settings (from the setup flow), the
//! loaded fonts/styles/label modes, and choosing a game action's face.
//!
//! A face is the action's icon from the user's icon folder when one matches,
//! else its label rendered in the default style and label mode.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use arc_swap::ArcSwap;
use macrodeck_lib::prelude::*;
use sc_core::LoadedBindings;
use sc_core::face::{FaceKit, TILE_SAFE_AREA, icon_face, icons, pad_for_tile};
use sc_core::labels::action_label;
use sc_core::model::GameAction;
use tracing::{info, warn};

use crate::actions::execute_binding::ExecuteBinding;

/// The folder the Stream Deck plugin used for fonts, styles, label modes and
/// abbreviations; shared, so a user's additions work in both.
pub fn user_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(crate::PLUGIN_ID))
}

/// What the setup flow stores. Keys are the flow's field names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FaceSettings {
    pub icon_folder: Option<PathBuf>,
    pub style: String,
    pub label_mode: String,
}

pub const ICON_FOLDER: &str = "icon_folder";
pub const STYLE: &str = "style";
pub const LABEL_MODE: &str = "label_mode";

pub struct FacesData {
    pub kit: Arc<FaceKit>,
    pub settings: FaceSettings,
    /// The image files in `settings.icon_folder`, listed when it was set.
    pub icon_files: Arc<Vec<String>>,
}

pub struct Faces(ArcSwap<FacesData>);

impl Default for Faces {
    fn default() -> Self {
        Self(ArcSwap::from_pointee(FacesData {
            kit: Arc::new(FaceKit::builtin()),
            settings: FaceSettings::default(),
            icon_files: Arc::default(),
        }))
    }
}

impl Faces {
    pub fn snapshot(&self) -> Arc<FacesData> {
        self.0.load_full()
    }

    fn update(&self, f: impl FnOnce(&FacesData) -> FacesData) {
        let next = f(&self.snapshot());
        self.0.store(Arc::new(next));
    }
}

/// Load the user's fonts, styles and label modes. Once, at start.
pub fn spawn_load_kit(cx: &Context) {
    spawn(cx, "sc-faces", |cx| {
        let kit = Arc::new(FaceKit::load(user_dir().as_deref()));
        if let Some(faces) = cx.try_ext::<Faces>() {
            faces.update(|d| FacesData {
                kit,
                settings: d.settings.clone(),
                icon_files: d.icon_files.clone(),
            });
        }
        invalidate(cx);
    });
}

/// Read the face settings the user stored with the setup flow. On session
/// open and whenever the config changes.
pub fn spawn_load_settings(cx: &Context) {
    spawn(cx, "sc-face-settings", |cx| {
        let settings = match read_settings(cx) {
            Ok(s) => s,
            Err(e) => {
                warn!("face settings not read: {e}");
                return;
            }
        };
        let icon_files = Arc::new(
            settings
                .icon_folder
                .as_deref()
                .map(icons::list_icon_files)
                .unwrap_or_default(),
        );
        info!(
            folder = ?settings.icon_folder,
            icons = icon_files.len(),
            style = settings.style,
            mode = settings.label_mode,
            "face settings"
        );
        if let Some(faces) = cx.try_ext::<Faces>() {
            faces.update(|d| FacesData {
                kit: d.kit.clone(),
                settings,
                icon_files,
            });
        }
        invalidate(cx);
    });
}

fn read_settings(cx: &Context) -> anyhow::Result<FaceSettings> {
    let md = cx.md();
    let Some(entry) = md.config_entries()?.into_iter().next() else {
        return Ok(FaceSettings::default());
    };
    let get = |key| -> anyhow::Result<String> {
        Ok(md.config_string(&entry.id, key)?.unwrap_or_default())
    };
    let folder = get(ICON_FOLDER)?;
    Ok(FaceSettings {
        icon_folder: (!folder.trim().is_empty()).then(|| PathBuf::from(folder.trim())),
        style: get(STYLE)?,
        label_mode: get(LABEL_MODE)?,
    })
}

/// Faces changed (settings, fonts, bindings): ask the host to fetch the
/// action icons again. Fails harmlessly while no session is open: the host
/// asks for icons when one opens.
pub fn invalidate(cx: &Context) {
    let _ = cx
        .md()
        .invalidate_icon(<ExecuteBinding as ActionStatic>::ID);
}

fn spawn(cx: &Context, name: &str, f: impl FnOnce(&Context) + Send + 'static) {
    let cx = cx.clone();
    if let Err(e) = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || f(&cx))
    {
        warn!("could not start {name}: {e}");
    }
}

// ── Choosing a face ─────────────────────────────────────────────────────────

/// What a game action's face is made from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FaceSource {
    /// An image file from the icon folder.
    Icon(PathBuf),
    /// A label, rendered.
    Label {
        text: String,
        style: String,
        mode: String,
    },
}

impl FaceSource {
    /// The face of `action`: the icon the user picked (`icon`, a file name in
    /// the icon folder), else its rendered label. Icons are never applied by
    /// matching alone: the best match is often wrong, so matching only orders
    /// the picker ([`icon_options`]), as on Stream Deck.
    pub fn for_action(
        faces: &FacesData,
        bindings: &LoadedBindings,
        action: &GameAction,
        icon: Option<&str>,
    ) -> Self {
        if let Some(folder) = &faces.settings.icon_folder
            && let Some(name) = icon.filter(|n| faces.icon_files.iter().any(|f| f == n))
        {
            return Self::Icon(folder.join(name));
        }
        Self::Label {
            text: action_label(action, &bindings.locale),
            style: faces.kit.style(&faces.settings.style).id.clone(),
            mode: faces.kit.mode(&faces.settings.label_mode).id.clone(),
        }
    }

    /// Changes whenever the picture would.
    pub fn version(&self) -> String {
        let mut h = DefaultHasher::new();
        self.hash(&mut h);
        format!("{:016x}", h.finish())
    }

    /// The version of the face padded for a tile: changes with the padding.
    pub fn tile_version(&self) -> String {
        format!(
            "{}-pad{}",
            self.version(),
            (TILE_SAFE_AREA * 1000.0).round()
        )
    }

    /// The image bytes (any type Macro Deck takes). Reads the icon file or
    /// renders the label.
    pub fn render(&self, kit: &FaceKit) -> anyhow::Result<Vec<u8>> {
        match self {
            Self::Icon(path) => icon_face(path),
            Self::Label { text, style, mode } => {
                kit.render_label(text, kit.style(style), kit.mode(mode), "")
            }
        }
    }

    /// The face as a PNG with the tile's safe area around it, for a tile that
    /// draws it as its whole background (whose rounded corner would clip it).
    pub fn render_for_tile(&self, kit: &FaceKit) -> anyhow::Result<Vec<u8>> {
        pad_for_tile(&self.render(kit)?, TILE_SAFE_AREA)
    }
}

/// The icon picker's list: the files matching `action` first (best first),
/// then the rest by name, all narrowed by `filter`; an explanation when no
/// icon folder is set up.
pub fn icon_options(
    cx: &Context,
    bindings: &LoadedBindings,
    action: Option<&GameAction>,
    filter: Option<&str>,
) -> OptionsResult {
    let Some(faces) = cx.try_ext::<Faces>().map(|f| f.snapshot()) else {
        return OptionsResult::default();
    };
    if faces.settings.icon_folder.is_none() {
        return OptionsResult::error(
            "No icon folder is set up. Choose one in the Star Citizen plugin's settings.",
        );
    }
    let matched: Vec<String> = action
        .map(|a| {
            let label = action_label(a, &bindings.locale);
            icons::match_icons(&a.name, &label, &faces.icon_files)
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        })
        .unwrap_or_default();
    let rest: Vec<String> = faces
        .icon_files
        .iter()
        .filter(|f| !matched.contains(f))
        .cloned()
        .collect();
    let words: Vec<String> = filter
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    OptionsResult::new(
        matched
            .into_iter()
            .chain(rest)
            .filter(|name| {
                let name = name.to_lowercase();
                words.iter().all(|w| name.contains(w))
            })
            .map(|name| (name.clone(), name)),
    )
}

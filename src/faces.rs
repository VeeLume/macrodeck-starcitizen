//! Button faces: the plugin-wide face settings (from the setup flow), the
//! loaded fonts/styles/label modes, and choosing an action's face.
//!
//! A face is an icon from the user's icon folder or a rendered text, on one
//! background that fills the tile, so both kinds look alike on a deck and no
//! button needs a background of its own.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use arc_swap::ArcSwap;
use macrodeck_lib::prelude::*;
use sc_core::LoadedBindings;
use sc_core::face::{
    Color, FaceKit, TILE_SAFE_AREA, dim_face, icon_face, icons, pad_for_tile, text_margin,
};
use sc_core::labels::action_label;
use sc_core::model::GameAction;
use serde_json::{Map, Value};
use tracing::{info, warn};

use crate::actions::execute_binding::ExecuteBinding;
use crate::actions::generate_binds::GenerateBinds;
use crate::actions::show_face::ShowFace;
use crate::actions::switch_installation::SwitchInstallation;
use crate::actions::toggle::Toggle;
use crate::state::{Bindings, BindingsStatus, Installs};

/// The folder the Stream Deck plugin used for fonts, styles, label modes and
/// abbreviations; shared, so a user's additions work in both.
pub fn user_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(crate::PLUGIN_ID))
}

/// What the setup flow stores. Keys are the flow's field names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceSettings {
    pub icon_folder: Option<PathBuf>,
    pub style: String,
    pub label_mode: String,
    /// `#rrggbb`; empty lets the button's own background show.
    pub background: String,
    /// The background of a lit face, `#rrggbb`; empty lights nothing.
    pub background_on: String,
    /// How a Toggle shows its state: [`TOGGLE_DIM`] or [`TOGGLE_LIT`].
    pub toggle_look: String,
}

impl Default for FaceSettings {
    fn default() -> Self {
        Self {
            icon_folder: None,
            style: DEFAULT_STYLE.into(),
            label_mode: DEFAULT_LABEL_MODE.into(),
            background: DEFAULT_BACKGROUND.into(),
            background_on: DEFAULT_BACKGROUND_ON.into(),
            toggle_look: TOGGLE_DIM.into(),
        }
    }
}

pub const DEFAULT_STYLE: &str = "sck3";
pub const DEFAULT_LABEL_MODE: &str = "smart";
/// What a Stream Deck key shows behind a transparent image.
pub const DEFAULT_BACKGROUND: &str = "#000000";
/// Behind the face of a system that is on.
pub const DEFAULT_BACKGROUND_ON: &str = "#14532d";

pub const ICON_FOLDER: &str = "icon_folder";
pub const STYLE: &str = "style";
pub const LABEL_MODE: &str = "label_mode";
pub const BACKGROUND: &str = "background";
pub const BACKGROUND_ON: &str = "background_on";
pub const TOGGLE_LOOK: &str = "toggle_look";
/// Off is drawn dimmed, on as usual.
pub const TOGGLE_DIM: &str = "dim";
/// On gets [`FaceSettings::background_on`], off is drawn as usual.
pub const TOGGLE_LIT: &str = "lit";
/// How much of a dimmed face shows.
const DIM_OPACITY: f32 = 0.35;

pub struct FacesData {
    pub kit: Arc<FaceKit>,
    pub settings: FaceSettings,
    /// The image files in `settings.icon_folder`, listed when it was set.
    pub icon_files: Arc<Vec<String>>,
}

impl FacesData {
    /// The icon to show instead of `icon` while a system is on: `picked`, else
    /// the version of `icon` for it, else `icon`.
    pub fn icon_when_on<'a>(&'a self, icon: &'a str, picked: &'a str) -> &'a str {
        if self.icon_files.iter().any(|f| f == picked) {
            return picked;
        }
        icons::on_variant(icon, &self.icon_files).unwrap_or(icon)
    }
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
    // A key an older setup did not ask for is its default, not empty.
    let get = |key, default: &str| -> anyhow::Result<String> {
        let stored = md.config_string(&entry.id, key)?;
        Ok(stored.unwrap_or_else(|| default.to_string()))
    };
    let folder = get(ICON_FOLDER, "")?;
    Ok(FaceSettings {
        icon_folder: (!folder.trim().is_empty()).then(|| PathBuf::from(folder.trim())),
        style: get(STYLE, DEFAULT_STYLE)?,
        label_mode: get(LABEL_MODE, DEFAULT_LABEL_MODE)?,
        background: get(BACKGROUND, DEFAULT_BACKGROUND)?,
        background_on: get(BACKGROUND_ON, DEFAULT_BACKGROUND_ON)?,
        toggle_look: get(TOGGLE_LOOK, TOGGLE_DIM)?,
    })
}

/// Faces changed (settings, fonts, bindings): ask the host to fetch the
/// action icons again. Fails harmlessly while no session is open: the host
/// asks for icons when one opens.
pub fn invalidate(cx: &Context) {
    for action in [
        ExecuteBinding::ID,
        GenerateBinds::ID,
        ShowFace::ID,
        Toggle::ID,
        SwitchInstallation::ID,
    ] {
        let _ = cx.md().invalidate_icon(action);
    }
}

/// The states of `actions` changed: ask the host for them and their icons. On
/// a thread of its own, so an action may call it.
pub fn refresh_states(cx: &Context, actions: &[&'static str]) {
    let actions = actions.to_vec();
    spawn(cx, "sc-refresh-states", move |cx| {
        for action in actions {
            let _ = cx.md().invalidate_icon(action);
            cx.md().state_changed(action);
        }
    });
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

/// A button's own choices over the plugin-wide ones. Empty means the default.
#[derive(Debug, Clone, Copy, Default)]
pub struct FaceOverrides<'a> {
    /// A file name in the icon folder.
    pub icon: &'a str,
    /// Text instead of the action's name.
    pub title: &'a str,
    pub style: &'a str,
    pub label_mode: &'a str,
    pub font: &'a str,
}

impl<'a> FaceOverrides<'a> {
    /// The choices in an action's parameters.
    pub fn from_parameters(parameters: &'a Map<String, Value>) -> Self {
        let text = |name: &str| parameters.get(name).and_then(Value::as_str).unwrap_or("");
        Self {
            icon: text("icon"),
            title: text("title"),
            style: text("style"),
            label_mode: text("labelMode"),
            font: text("font"),
        }
    }
}

/// The first text that is not blank.
fn first<'a>(own: &'a str, default: &'a str) -> &'a str {
    Some(own.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or(default)
}

/// What a face is made from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FacePicture {
    /// An image file from the icon folder.
    Icon(PathBuf),
    /// A text, rendered.
    Label {
        text: String,
        style: String,
        mode: String,
        font: String,
    },
}

/// A picture and the background it is put on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaceSource {
    picture: FacePicture,
    /// `#rrggbb`, or empty.
    background: String,
    /// Drawn faint, as switched off.
    dimmed: bool,
}

impl FaceSource {
    /// The face of `action`: the icon the user picked, else the title or the
    /// action's name, rendered. Icons are never applied by matching alone: the
    /// best match is often wrong, so matching only orders the picker
    /// ([`icon_options`]), as on Stream Deck.
    pub fn for_action(
        faces: &FacesData,
        bindings: &LoadedBindings,
        action: &GameAction,
        overrides: &FaceOverrides,
    ) -> Self {
        Self::chosen(faces, overrides).unwrap_or_else(|| {
            let name = action_label(action, &bindings.locale);
            Self::text(faces, &name, overrides)
        })
    }

    /// What the user chose: the icon, else the title, rendered. `None` without
    /// either.
    pub fn chosen(faces: &FacesData, overrides: &FaceOverrides) -> Option<Self> {
        if let Some(folder) = &faces.settings.icon_folder
            && faces.icon_files.iter().any(|f| f == overrides.icon)
        {
            return Some(Self {
                picture: FacePicture::Icon(folder.join(overrides.icon)),
                background: faces.settings.background.clone(),
                dimmed: false,
            });
        }
        let title = overrides.title.trim();
        (!title.is_empty()).then(|| Self::text(faces, title, overrides))
    }

    /// `text`, rendered. A line break in it stays one.
    pub fn text(faces: &FacesData, text: &str, overrides: &FaceOverrides) -> Self {
        let style = first(overrides.style, &faces.settings.style);
        let mode = first(overrides.label_mode, &faces.settings.label_mode);
        let style = faces.kit.style(style);
        // A style with a background of its own keeps it up to the edge.
        let (fill, _) = style.fill_and_border();
        let background = if fill.a == 255 {
            format!("#{:02x}{:02x}{:02x}", fill.r, fill.g, fill.b)
        } else {
            faces.settings.background.clone()
        };
        Self {
            picture: FacePicture::Label {
                text: text.to_string(),
                style: style.id.clone(),
                mode: faces.kit.mode(mode).id.clone(),
                font: overrides.font.trim().to_string(),
            },
            background,
            dimmed: false,
        }
    }

    /// The face of something switched off: drawn faint.
    pub fn dimmed(mut self) -> Self {
        self.dimmed = true;
        self
    }

    /// The face of a system that is on: on the background set up for that.
    pub fn lit(mut self, faces: &FacesData) -> Self {
        let on = &faces.settings.background_on;
        if !on.is_empty() {
            self.background = on.clone();
        }
        self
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
        match &self.picture {
            FacePicture::Icon(path) => icon_face(path),
            FacePicture::Label {
                text,
                style,
                mode,
                font,
            } => kit.render_label(text, kit.style(style), kit.mode(mode), font),
        }
    }

    /// The face as a PNG inside the tile's safe area, on its background up to
    /// the edge: a tile draws it as its whole background, whose rounded corner
    /// would clip it.
    pub fn render_for_tile(&self, kit: &FaceKit) -> anyhow::Result<Vec<u8>> {
        let background = Color::from_hex(&self.background);
        let margin = match &self.picture {
            FacePicture::Icon(_) => TILE_SAFE_AREA,
            FacePicture::Label { style, .. } => text_margin(kit.style(style)),
        };
        let mut face = self.render(kit)?;
        if self.dimmed {
            face = dim_face(&face, DIM_OPACITY)?;
        }
        pad_for_tile(&face, margin, background)
    }

    /// The answer to `actions/icon`.
    pub fn snapshot(&self) -> IconSnapshot {
        IconSnapshot::content(self.tile_version(), "image/png")
    }

    /// The answer to `actions/icon.content` for `version`.
    pub fn content(&self, cx: &Context, version: &str) -> Option<IconContent> {
        if self.tile_version() != version {
            return None;
        }
        let kit = cx.try_ext::<Faces>()?.snapshot().kit.clone();
        match self.render_for_tile(&kit) {
            Ok(bytes) => Some(IconContent::png(bytes)),
            Err(e) => {
                warn!("face not rendered: {e:#}");
                None
            }
        }
    }
}

/// The installation in use, as a face: channel, version and, when `counts`,
/// how many actions there are.
pub fn installation_face(cx: &Context, counts: bool) -> Option<FaceSource> {
    let faces = cx.try_ext::<Faces>()?.snapshot();
    let installs = cx.try_ext::<Installs>()?.snapshot();
    let bindings = cx.try_ext::<Bindings>()?.snapshot();
    let mut lines = Vec::new();
    match installs.current() {
        Some(install) => {
            lines.push(install.channel.display_name().to_string());
            let version = crate::variables::version(install);
            lines.push(version.split('-').next().unwrap_or_default().to_string());
        }
        None => lines.push("No game".into()),
    }
    if counts {
        match &bindings.status {
            BindingsStatus::Loaded(loaded) => {
                lines.push(format!("{} binds", crate::binding::counts(loaded).0));
            }
            BindingsStatus::Loading => lines.push("Loading".into()),
            BindingsStatus::Waiting(_) => lines.push("Waiting".into()),
            BindingsStatus::Failed(_) => lines.push("Failed".into()),
            BindingsStatus::NotLoaded => {}
        }
    }
    let overrides = FaceOverrides {
        label_mode: "none",
        ..FaceOverrides::default()
    };
    Some(FaceSource::text(
        &faces,
        &lines.join("\n").to_uppercase(),
        &overrides,
    ))
}

/// The loaded key styles, label modes or fonts, for a picker: what
/// `parameter` asks for.
pub fn look_options(cx: &Context, parameter: &str) -> OptionsResult {
    let Some(faces) = cx.try_ext::<Faces>().map(|f| f.snapshot()) else {
        return OptionsResult::default();
    };
    let kit = &faces.kit;
    match parameter {
        "style" => OptionsResult::new(kit.styles().iter().map(|s| (s.id.clone(), s.name.clone()))),
        "labelMode" => {
            OptionsResult::new(kit.modes().iter().map(|m| (m.id.clone(), m.name.clone())))
        }
        "font" => OptionsResult::new(kit.fonts().iter().cloned()),
        _ => OptionsResult::default(),
    }
}

/// The icon picker's list: the files matching `action` first (best first),
/// then the rest by name, all narrowed by `filter`; an explanation when no
/// icon folder is set up.
pub fn icon_options(
    cx: &Context,
    action: Option<(&LoadedBindings, &GameAction)>,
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
        .map(|(bindings, a)| {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn faces() -> FacesData {
        FacesData {
            kit: Arc::new(FaceKit::builtin()),
            settings: FaceSettings {
                icon_folder: Some(PathBuf::from("icons")),
                ..FaceSettings::default()
            },
            icon_files: Arc::new(vec!["doors.png".into()]),
        }
    }

    fn action() -> GameAction {
        GameAction {
            name: "v_lock_doors".into(),
            label_key: "@ui_v_lock_doors".into(),
            bindings: vec![],
            activation_mode: None,
            states: vec![],
        }
    }

    fn face(overrides: FaceOverrides) -> FaceSource {
        FaceSource::for_action(&faces(), &LoadedBindings::default(), &action(), &overrides)
    }

    #[test]
    fn an_icon_wins_over_a_title_and_a_missing_one_does_not() {
        let icon = face(FaceOverrides {
            icon: "doors.png",
            title: "DOORS",
            ..Default::default()
        });
        assert_eq!(
            icon.picture,
            FacePicture::Icon(PathBuf::from("icons").join("doors.png"))
        );
        let gone = face(FaceOverrides {
            icon: "gone.png",
            title: " DOORS ",
            ..Default::default()
        });
        let FacePicture::Label {
            text, style, mode, ..
        } = gone.picture
        else {
            panic!("a text");
        };
        assert_eq!((&*text, &*style, &*mode), ("DOORS", "sck3", "smart"));
    }

    #[test]
    fn without_an_action_only_a_choice_makes_a_face() {
        let chosen = |icon, title| {
            let overrides = FaceOverrides {
                icon,
                title,
                ..Default::default()
            };
            FaceSource::chosen(&faces(), &overrides).map(|f| f.picture)
        };
        assert_eq!(chosen("", " "), None);
        assert_eq!(chosen("gone.png", ""), None);
        assert!(matches!(
            chosen("doors.png", "X"),
            Some(FacePicture::Icon(_))
        ));
        assert!(matches!(chosen("", "X"), Some(FacePicture::Label { .. })));
    }

    #[test]
    fn icons_and_texts_share_one_background() {
        let icon = face(FaceOverrides {
            icon: "doors.png",
            ..Default::default()
        });
        let text = face(FaceOverrides::default());
        assert_eq!(icon.background, "#000000");
        assert_eq!(text.background, icon.background);
        // A style that brings its own background keeps it.
        let own = face(FaceOverrides {
            style: "default",
            ..Default::default()
        });
        assert_eq!(own.background, "#141423");
    }

    #[test]
    fn the_icon_when_on_is_the_picked_then_the_matching_one() {
        let mut data = faces();
        data.icon_files = Arc::new(
            ["esp-icon.png", "esp-on-icon.png", "doors.png"]
                .map(String::from)
                .into(),
        );
        let on = |icon, picked| data.icon_when_on(icon, picked).to_string();
        assert_eq!(on("esp-icon.png", ""), "esp-on-icon.png");
        assert_eq!(on("esp-icon.png", "doors.png"), "doors.png");
        assert_eq!(on("esp-icon.png", "gone.png"), "esp-on-icon.png");
        assert_eq!(on("doors.png", ""), "doors.png");
        assert_eq!(on("", ""), "");
    }

    #[test]
    fn a_dimmed_face_has_its_own_version() {
        let plain = face(FaceOverrides::default());
        assert_ne!(plain.clone().dimmed().tile_version(), plain.tile_version());
    }

    #[test]
    fn a_lit_face_has_its_own_background_and_version() {
        let plain = face(FaceOverrides::default());
        let lit = plain.clone().lit(&faces());
        assert_eq!(lit.background, DEFAULT_BACKGROUND_ON);
        assert_ne!(lit.tile_version(), plain.tile_version());
        let mut off = faces();
        off.settings.background_on = String::new();
        assert_eq!(plain.clone().lit(&off), plain);
    }

    #[test]
    fn every_choice_changes_the_version() {
        let plain = face(FaceOverrides::default()).tile_version();
        let others = [
            FaceOverrides {
                title: "X",
                ..Default::default()
            },
            FaceOverrides {
                style: "default",
                ..Default::default()
            },
            FaceOverrides {
                label_mode: "compact",
                ..Default::default()
            },
            FaceOverrides {
                font: "Other",
                ..Default::default()
            },
        ];
        for other in others {
            assert_ne!(face(other).tile_version(), plain);
        }
    }
}

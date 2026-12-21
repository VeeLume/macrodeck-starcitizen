//! Button faces: the plugin-wide face settings (from the setup flow), the
//! loaded fonts/styles/label modes and icon pack, and choosing an action's face.
//!
//! A face is a picture of the bundled SCK3 pack or a rendered text, on one
//! background that fills the tile, so both kinds look alike on a deck and no
//! button needs a background of its own. The plugin draws the pack's frame,
//! glow and on fill itself ([`Decor`]), in the style's colour.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use arc_swap::ArcSwap;
use macrodeck_lib::prelude::*;
use sc_core::LoadedBindings;
use sc_core::face::decor::{Decor, Look};
use sc_core::face::pack::{self, ActionFaces, DefaultFace, IconPack, PACK_KEY};
use sc_core::face::{
    Color, FaceKit, TILE_SAFE_AREA, decorate_image, dim_face, pad_for_tile, text_margin,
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
use crate::background::spawn;
use crate::state::{Bindings, BindingsStatus, Installs};
use crate::user_file;

/// The folder the Stream Deck plugin used for fonts, styles, label modes and
/// abbreviations; shared, so a user's additions work in both.
pub fn user_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(crate::PLUGIN_ID))
}

/// What the setup flow stores. Keys are the flow's field names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceSettings {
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

pub const STYLE: &str = "style";
pub const LABEL_MODE: &str = "label_mode";
pub const BACKGROUND: &str = "background";
pub const BACKGROUND_ON: &str = "background_on";
pub const TOGGLE_LOOK: &str = "toggle_look";
/// Off is drawn dimmed, on as usual.
pub const TOGGLE_DIM: &str = "dim";
/// On gets [`FaceSettings::background_on`], off is drawn as usual.
pub const TOGGLE_LIT: &str = "lit";
/// How much of a dimmed face shows, in %.
const DIM_OPACITY: u8 = 35;
/// How much of the face shows while the system's state is not available, in %:
/// well below a dimmed one.
const FAINT_OPACITY: u8 = 15;
/// The label mode of the pack's own texts: they are written as the pack draws them.
const PACK_TEXT_MODE: &str = "none";

#[derive(Clone)]
pub struct FacesData {
    pub kit: Arc<FaceKit>,
    pub settings: FaceSettings,
    /// The pictures of the bundled pack; `None` until loaded, or when it is missing.
    pub pack: Option<Arc<IconPack>>,
    /// Macro Deck's library id of each bundled icon, to its name: what an icon
    /// parameter holds when the user picked one of them.
    pub icon_ids: Arc<HashMap<String, &'static str>>,
}

pub struct Faces {
    data: ArcSwap<FacesData>,
    /// One update at a time: the kit, the settings and the icon ids load at once.
    updating: Mutex<()>,
}

impl Default for Faces {
    fn default() -> Self {
        Self {
            data: ArcSwap::from_pointee(FacesData {
                kit: Arc::new(FaceKit::builtin()),
                settings: FaceSettings::default(),
                pack: None,
                icon_ids: Arc::default(),
            }),
            updating: Mutex::default(),
        }
    }
}

impl Faces {
    pub fn snapshot(&self) -> Arc<FacesData> {
        self.data.load_full()
    }

    fn update(&self, f: impl FnOnce(&mut FacesData)) {
        let _one_at_a_time = self.updating.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = (*self.snapshot()).clone();
        f(&mut next);
        self.data.store(Arc::new(next));
    }
}

/// Load the user's fonts, styles and label modes, and the bundled icon pack.
/// Once, at start.
pub fn spawn_load_kit(cx: &Context) {
    spawn(cx, "sc-faces", |cx| {
        let kit = Arc::new(FaceKit::load(user_dir().as_deref()));
        let pack = match macrodeck_lib::bundled_icon_pack_path(PACK_KEY) {
            Some(path) => match IconPack::open(&path) {
                Ok(pack) => {
                    info!(icons = pack.len(), path = %path.display(), "icon pack loaded");
                    Some(Arc::new(pack))
                }
                Err(e) => {
                    warn!("icon pack not read: {e:#}");
                    None
                }
            },
            None => {
                warn!("the bundled icon pack {PACK_KEY} is missing: faces are texts only");
                None
            }
        };
        if let Some(faces) = cx.try_ext::<Faces>() {
            faces.update(|d| {
                d.kit = kit;
                d.pack = pack;
            });
        }
        invalidate(cx);
    });
}

/// Where the icon id map is kept between sessions.
fn icon_ids_file() -> Option<PathBuf> {
    Some(user_dir()?.join("icon-ids.json"))
}

/// Learn Macro Deck's library id of every bundled icon: an icon parameter
/// holds that id. Once Macro Deck knows the pack (`IconPacksReady`). The map is
/// kept on disk and one call checks it, since a new import of the pack gives
/// all icons new ids; building it anew takes about 40 s at the rate Macro Deck
/// takes calls. A kept map that misses icons of the pack is built anew.
pub fn spawn_map_icons(cx: &Context) {
    spawn(cx, "sc-icon-ids", |cx| {
        let md = cx.md();
        let names = pack::table().icon_names();
        let id_of = |name: &str| {
            md.plugin_icon_resource(PACK_KEY, name)
                .map(|r| r.and_then(|r| r.icon_id().map(str::to_string)))
        };
        let kept: HashMap<String, String> = icon_ids_file()
            .and_then(|f| user_file::read(&f))
            .unwrap_or_default();
        let probe = names[0];
        let probed = match id_of(probe) {
            Ok(Some(id)) => id,
            Ok(None) => {
                warn!("Macro Deck does not know the bundled icon pack: picked icons show plain");
                return;
            }
            Err(e) => {
                warn!("icon ids not read: {e}");
                return;
            }
        };
        // Kept for this pack: the probe's id matches and it has every icon,
        // so a pack with icons added or renamed is mapped anew.
        let still_valid = kept.get(&probed).is_some_and(|name| name == probe)
            && kept.len() == names.len()
            && kept.values().all(|name| pack::table().icon(name).is_some());
        let ids = if still_valid {
            kept
        } else {
            info!("mapping the icon pack's library ids");
            let mut ids = HashMap::new();
            for name in &names {
                match id_of(name) {
                    Ok(Some(id)) => {
                        ids.insert(id, name.to_string());
                    }
                    Ok(None) => {}
                    Err(e) => {
                        warn!("icon ids not read: {e}");
                        return;
                    }
                }
            }
            if let Some(file) = icon_ids_file()
                && let Err(e) = user_file::write(&file, &ids)
            {
                warn!("icon ids not kept: {e}");
            }
            ids
        };
        let ids: HashMap<String, &'static str> = ids
            .into_iter()
            .filter_map(|(id, name)| Some((id, pack::table().icon_name(&name)?)))
            .collect();
        info!(icons = ids.len(), kept = still_valid, "icon ids mapped");
        if let Some(faces) = cx.try_ext::<Faces>() {
            faces.update(|d| d.icon_ids = Arc::new(ids));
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
        info!(
            style = settings.style,
            mode = settings.label_mode,
            "face settings"
        );
        if let Some(faces) = cx.try_ext::<Faces>() {
            faces.update(|d| d.settings = settings);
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
    Ok(FaceSettings {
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

// ── The parameters of a face ────────────────────────────────────────────────

/// The icon picker: Macro Deck's icon browser.
pub fn icon_param(description: &str) -> Param {
    Param::icon("icon", "Icon").description(description)
}

/// What a title can hold.
pub const TITLE_HELP: &str =
    "Shown when no icon is picked. Write \\n for a new line and [WORD] for a word in a box.";

/// An SCK3 icon by its name: a list, so it can also take a variable (the
/// icon picker cannot). Used when no icon is picked.
pub fn icon_name_param() -> Param {
    Param::dynamic_choice("iconName", "Icon by name")
        .searchable()
        .placeholder("Search SCK3 icons")
        .description("Used when no icon is picked. It can also take a variable that holds an SCK3 icon's name.")
}

const FRAMES: &[(&str, &str)] = &[
    ("full", "Full"),
    ("open-left", "Open on the left"),
    ("open-right", "Open on the right"),
    ("open-top", "Open at the top"),
    ("open-bottom", "Open at the bottom"),
    ("sides", "Sides only"),
    ("none", "None"),
];
const ORNAMENTS: &[(&str, &str)] = &[
    ("none", "None"),
    ("brackets", "Corner brackets"),
    ("brackets-wide", "Corner brackets, wide"),
    ("brackets-in", "Corner brackets, inward"),
    ("crosshair", "Crosshair"),
    ("diagonals", "Corner lines"),
    ("cross", "Cross"),
];
const LOOKS: &[(&str, &str)] = &[("plain", "Plain"), ("highlight", "Glow"), ("on", "On fill")];

/// How the face looks: frame, ornament and look, over the picked icon's own,
/// then style, label mode and font, over the plugin's. The end of every form
/// with a face. Lists filled by [`look_options`], so each can also take a
/// variable holding the value (`highlight` for the glow, say).
pub fn decor_params(def: ActionDefinition) -> ActionDefinition {
    let decor = |name: &str, label: &str| {
        Param::dynamic_choice(name, label).placeholder("As the icon has it")
    };
    def.param(decor("frame", "Frame"))
        .param(decor("ornament", "Ornament"))
        .param(decor("look", "Look"))
        .param(Param::dynamic_choice("style", "Style").placeholder("Plugin default"))
        .param(Param::dynamic_choice("labelMode", "Label mode").placeholder("Plugin default"))
        .param(Param::dynamic_choice("font", "Font").placeholder("Style default"))
}

/// The parameters [`look_options`] fills.
pub fn is_look_parameter(parameter: &str) -> bool {
    matches!(
        parameter,
        "style" | "labelMode" | "font" | "frame" | "ornament" | "look" | "iconName"
    )
}

// ── Choosing a face ─────────────────────────────────────────────────────────

/// A button's own choices over the plugin-wide ones. Empty means the default.
#[derive(Debug, Clone, Default)]
pub struct FaceOverrides<'a> {
    /// A bundled icon's name.
    pub icon: &'a str,
    /// An icon of another pack in Macro Deck's library: shown as it is.
    pub other_icon: Option<IconRef>,
    /// Text instead of the action's name.
    pub title: &'a str,
    pub style: &'a str,
    pub label_mode: &'a str,
    pub font: &'a str,
    pub frame: &'a str,
    pub ornament: &'a str,
    pub look: &'a str,
}

impl<'a> FaceOverrides<'a> {
    /// The choices in an action's parameters.
    pub fn from_parameters(parameters: &'a Map<String, Value>, faces: &FacesData) -> Self {
        let text = |name: &str| parameters.get(name).and_then(Value::as_str).unwrap_or("");
        let (icon, other_icon) = match picked_icon(faces, parameters, "icon") {
            ("", None) => (icon_by_name(faces, text("iconName")), None),
            picked => picked,
        };
        Self {
            icon,
            other_icon,
            title: text("title"),
            style: text("style"),
            label_mode: text("labelMode"),
            font: text("font"),
            frame: text("frame"),
            ornament: text("ornament"),
            look: text("look"),
        }
    }

    /// Shows the icon picked in parameter `name` instead, if there is one.
    pub fn use_icon(
        &mut self,
        parameters: &Map<String, Value>,
        faces: &FacesData,
        name: &str,
    ) -> bool {
        let (icon, other_icon) = picked_icon(faces, parameters, name);
        if icon.is_empty() && other_icon.is_none() {
            return false;
        }
        self.icon = icon;
        self.other_icon = other_icon;
        true
    }

    /// `base` with the frame, ornament and look the button picked.
    fn decor(&self, base: Decor) -> Decor {
        let own = |v: &str| Value::String(v.trim().into());
        Decor {
            frame: serde_json::from_value(own(self.frame)).unwrap_or(base.frame),
            ornament: serde_json::from_value(own(self.ornament)).unwrap_or(base.ornament),
            look: serde_json::from_value(own(self.look)).unwrap_or(base.look),
        }
    }

    /// Whether the button picked any of frame, ornament and look.
    fn has_decor(&self) -> bool {
        [self.frame, self.ornament, self.look]
            .iter()
            .any(|v| !v.trim().is_empty())
    }
}

/// The icon in an icon parameter: one of the pack's, by name, or another of
/// Macro Deck's library.
fn picked_icon(
    faces: &FacesData,
    parameters: &Map<String, Value>,
    name: &str,
) -> (&'static str, Option<IconRef>) {
    let Some(icon) = IconRef::param(parameters, name) else {
        return ("", None);
    };
    let own = if icon.is_icon_pack() {
        faces.icon_ids.get(&icon.reference).copied()
    } else {
        icon.plugin_icon_parts()
            .filter(|(key, _)| *key == PACK_KEY)
            .and_then(|(_, name)| pack::table().icon_name(name))
    };
    match own {
        Some(name) => (name, None),
        None => ("", Some(icon)),
    }
}

/// A bundled icon by its name, or by its id in Macro Deck's library (what a
/// variable may hold); empty when it is neither.
fn icon_by_name(faces: &FacesData, value: &str) -> &'static str {
    let value = value.trim();
    pack::table()
        .icon_name(value)
        .or_else(|| faces.icon_ids.get(value).copied())
        .unwrap_or("")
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
    /// A picture of the bundled pack, in the colour of `style`.
    Pack {
        name: String,
        decor: Decor,
        style: String,
    },
    /// A text, rendered; with `decor`, in the pack's look.
    Label {
        text: String,
        style: String,
        mode: String,
        font: String,
        decor: Option<Decor>,
    },
    /// An icon of another pack: Macro Deck draws it.
    Library(IconRef),
}

/// A picture and the background it is put on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaceSource {
    picture: FacePicture,
    /// `#rrggbb`, or empty.
    background: String,
    /// How much of it shows, in %: less for something switched off.
    opacity: u8,
    /// [`FaceKit::fingerprint`]: the ids above stay the same when the user
    /// edits what they stand for.
    kit: u64,
}

impl FaceSource {
    /// The face of the game action `value` (`map::action`): what the user
    /// picked, else the pack's face for it, else its name rendered.
    pub fn for_action(
        faces: &FacesData,
        bindings: &LoadedBindings,
        value: &str,
        action: &GameAction,
        overrides: &FaceOverrides,
    ) -> Self {
        Self::chosen(faces, overrides)
            .or_else(|| Self::from_table(faces, table_faces(value)?, false, overrides))
            .unwrap_or_else(|| {
                // Square brackets would box a word (`[Experimental] VR`).
                let name = action_label(action, &bindings.locale)
                    .replace('[', "(")
                    .replace(']', ")");
                Self::text(faces, &name, overrides)
            })
    }

    /// What the user chose: the icon, else the title, rendered. `None` without
    /// either.
    pub fn chosen(faces: &FacesData, overrides: &FaceOverrides) -> Option<Self> {
        if let Some(icon) = &overrides.other_icon {
            return Some(Self::plain(faces, FacePicture::Library(icon.clone())));
        }
        if let Some(face) = Self::pack_icon(faces, overrides.icon, overrides) {
            return Some(face);
        }
        let title = overrides.title.trim();
        (!title.is_empty()).then(|| Self::text(faces, title, overrides))
    }

    /// The pack's face for an action: its default, an icon or the text, or
    /// with `on` its on picture.
    pub fn from_table(
        faces: &FacesData,
        table: &ActionFaces,
        on: bool,
        overrides: &FaceOverrides,
    ) -> Option<Self> {
        let icon = |list: &[String]| {
            list.first()
                .and_then(|name| Self::pack_icon(faces, name, overrides))
        };
        if on && let Some(face) = icon(&table.on) {
            return Some(face);
        }
        let text = || {
            let text = table.text.as_ref()?;
            let mode = first(overrides.label_mode, PACK_TEXT_MODE);
            Some(Self::decorated_text(
                faces,
                &text.text,
                overrides.decor(text.decor),
                FaceOverrides {
                    label_mode: mode,
                    ..overrides.clone()
                },
            ))
        };
        match table.default {
            DefaultFace::Icon => icon(&table.icons).or_else(text),
            DefaultFace::Text => text().or_else(|| icon(&table.icons)),
        }
    }

    /// The bundled icon `name` with its decor and the button's changes to it;
    /// `None` without that icon or the pack.
    fn pack_icon(faces: &FacesData, name: &str, overrides: &FaceOverrides) -> Option<Self> {
        faces.pack.as_ref()?;
        let decor = *pack::table().icon(name)?;
        let style = first(overrides.style, &faces.settings.style);
        Some(Self::plain(
            faces,
            FacePicture::Pack {
                name: name.to_string(),
                decor: overrides.decor(decor),
                style: faces.kit.style(style).id.clone(),
            },
        ))
    }

    fn plain(faces: &FacesData, picture: FacePicture) -> Self {
        Self {
            picture,
            background: faces.settings.background.clone(),
            opacity: 100,
            kit: faces.kit.fingerprint(),
        }
    }

    /// `text`, rendered. A line break in it stays one, and a word in square
    /// brackets gets a box. With a frame, ornament or look picked, in the
    /// pack's look.
    pub fn text(faces: &FacesData, text: &str, overrides: &FaceOverrides) -> Self {
        if overrides.has_decor() {
            return Self::decorated_text(
                faces,
                text,
                overrides.decor(Decor::default()),
                overrides.clone(),
            );
        }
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
                decor: None,
            },
            background,
            opacity: 100,
            kit: faces.kit.fingerprint(),
        }
    }

    fn decorated_text(
        faces: &FacesData,
        text: &str,
        decor: Decor,
        overrides: FaceOverrides,
    ) -> Self {
        let style = first(overrides.style, &faces.settings.style);
        let mode = first(overrides.label_mode, &faces.settings.label_mode);
        Self::plain(
            faces,
            FacePicture::Label {
                text: text.to_string(),
                style: faces.kit.style(style).id.clone(),
                mode: faces.kit.mode(mode).id.clone(),
                font: overrides.font.trim().to_string(),
                decor: Some(decor),
            },
        )
    }

    /// The face of something switched on, where the picture does not show it:
    /// the pack's on fill.
    pub fn filled(mut self) -> Self {
        match &mut self.picture {
            FacePicture::Pack { decor, .. }
            | FacePicture::Label {
                decor: Some(decor), ..
            } if decor.look == Look::Plain => decor.look = Look::On,
            _ => {}
        }
        self
    }

    /// The face of something switched off: drawn faint.
    pub fn dimmed(mut self) -> Self {
        self.opacity = DIM_OPACITY;
        self
    }

    /// The face of a system whose state is not available.
    pub fn faint(mut self) -> Self {
        self.opacity = FAINT_OPACITY;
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

    /// Changes whenever the picture would, also with an update of the plugin:
    /// Macro Deck keeps a picture by its version while the plugin restarts.
    pub fn version(&self) -> String {
        let mut h = DefaultHasher::new();
        env!("CARGO_PKG_VERSION").hash(&mut h);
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

    /// The image bytes (any type Macro Deck takes): the pack's picture
    /// decorated, or the label rendered.
    pub fn render(&self, faces: &FacesData) -> anyhow::Result<Vec<u8>> {
        let kit = &faces.kit;
        match &self.picture {
            FacePicture::Pack { name, decor, style } => {
                let pack = faces
                    .pack
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("the icon pack is not loaded"))?;
                decorate_image(&pack.picture(name)?, kit.style(style).text_color, decor)
            }
            FacePicture::Label {
                text,
                style,
                mode,
                font,
                decor,
            } => match decor {
                Some(decor) => {
                    kit.render_decorated(text, kit.style(style), kit.mode(mode), font, decor)
                }
                None => kit.render_label(text, kit.style(style), kit.mode(mode), font),
            },
            FacePicture::Library(_) => anyhow::bail!("Macro Deck draws a library icon"),
        }
    }

    /// The face as a PNG inside the tile's safe area, on its background up to
    /// the edge: a tile draws it as its whole background, whose rounded corner
    /// would clip it.
    pub fn render_for_tile(&self, faces: &FacesData) -> anyhow::Result<Vec<u8>> {
        let background = Color::from_hex(&self.background);
        let margin = match &self.picture {
            FacePicture::Label {
                style, decor: None, ..
            } => text_margin(faces.kit.style(style)),
            // The frame sits where the pack's icons have it.
            _ => TILE_SAFE_AREA,
        };
        let mut face = self.render(faces)?;
        if self.opacity < 100 {
            face = dim_face(&face, f32::from(self.opacity) / 100.0)?;
        }
        pad_for_tile(&face, margin, background)
    }

    /// The answer to `actions/icon`.
    pub fn snapshot(&self) -> IconSnapshot {
        match &self.picture {
            FacePicture::Library(icon) => IconSnapshot::reference(self.tile_version(), icon),
            _ => IconSnapshot::content(self.tile_version(), "image/png"),
        }
    }

    /// The answer to `actions/icon.content` for `version`.
    pub fn content(&self, cx: &Context, version: &str) -> Option<IconContent> {
        if self.tile_version() != version {
            return None;
        }
        let faces = cx.try_ext::<Faces>()?.snapshot();
        match self.render_for_tile(&faces) {
            Ok(bytes) => Some(IconContent::png(bytes)),
            Err(e) => {
                warn!("face not rendered: {e:#}");
                None
            }
        }
    }
}

/// The pack's faces for the game action `value` (`map::action`).
pub fn table_faces(value: &str) -> Option<&'static ActionFaces> {
    let (map, action) = value.split_once(crate::binding::SEPARATOR)?;
    pack::table().action(map, action)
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

/// The options of a face parameter ([`is_look_parameter`]): the loaded key
/// styles, label modes or fonts, the frames, ornaments and looks, or the
/// bundled icons matching all words of `filter`.
pub fn look_options(cx: &Context, parameter: &str, filter: Option<&str>) -> OptionsResult {
    let fixed = |options: &[(&str, &str)]| {
        OptionsResult::new(options.iter().map(|(v, l)| (v.to_string(), l.to_string())))
    };
    match parameter {
        "frame" => return fixed(FRAMES),
        "ornament" => return fixed(ORNAMENTS),
        "look" => return fixed(LOOKS),
        "iconName" => {
            let words = crate::binding::search_words(filter);
            return OptionsResult::new(
                pack::table()
                    .icon_names()
                    .into_iter()
                    .filter(|name| words.iter().all(|w| name.contains(w.as_str())))
                    .map(|name| (name.to_string(), name.to_string())),
            );
        }
        _ => {}
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use sc_core::face::decor::{Frame, Ornament};

    const DOORS: &str = "spaceship_general::v_lock_all_doors";
    const CHAT: &str = "default::focus_on_chat_textinput";
    const PICKED_ID: &str = "0f8f0000-0000-4000-8000-000000000001";

    fn faces() -> FacesData {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("bundle/icon-packs")
            .join(format!("{PACK_KEY}.macroDeckIconPack"));
        FacesData {
            kit: Arc::new(FaceKit::builtin()),
            settings: FaceSettings::default(),
            pack: Some(Arc::new(IconPack::open(&path).unwrap())),
            icon_ids: Arc::new(HashMap::from([(PICKED_ID.to_string(), "nav.comms")])),
        }
    }

    fn action(name: &str) -> GameAction {
        GameAction {
            name: name.into(),
            label_key: format!("@ui_{name}").into(),
            bindings: vec![],
            axis: false,
            activation_mode: None,
        }
    }

    fn params(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    fn face_of(value: &str, parameters: &Map<String, Value>) -> FaceSource {
        let faces = faces();
        let overrides = FaceOverrides::from_parameters(parameters, &faces);
        let name = value.split_once("::").unwrap().1;
        FaceSource::for_action(
            &faces,
            &LoadedBindings::default(),
            value,
            &action(name),
            &overrides,
        )
    }

    #[test]
    fn an_icon_by_name_counts_when_no_icon_is_picked() {
        let faces = faces();
        let by_name = params(&[("iconName", Value::from("seat.light-amplification"))]);
        assert_eq!(
            FaceOverrides::from_parameters(&by_name, &faces).icon,
            "seat.light-amplification"
        );
        // A variable may hold the library id instead.
        let by_id = params(&[("iconName", Value::from(PICKED_ID))]);
        assert_eq!(
            FaceOverrides::from_parameters(&by_id, &faces).icon,
            "nav.comms"
        );
        let both = params(&[
            ("icon", Value::from(PICKED_ID)),
            ("iconName", Value::from("seat.light-amplification")),
        ]);
        assert_eq!(
            FaceOverrides::from_parameters(&both, &faces).icon,
            "nav.comms"
        );
        let unknown = params(&[("iconName", Value::from("no.such-icon"))]);
        assert_eq!(FaceOverrides::from_parameters(&unknown, &faces).icon, "");
    }

    #[test]
    fn a_second_icon_parameter_replaces_the_icon_only_when_picked() {
        let faces = faces();
        let parameters = params(&[("iconOn", Value::from(PICKED_ID))]);
        let mut overrides = FaceOverrides::from_parameters(&parameters, &faces);
        assert_eq!(overrides.icon, "");
        assert!(!overrides.use_icon(&parameters, &faces, "missing"));
        assert_eq!(overrides.icon, "");
        assert!(overrides.use_icon(&parameters, &faces, "iconOn"));
        assert_eq!(overrides.icon, "nav.comms");
        assert!(overrides.other_icon.is_none());
    }

    #[test]
    fn a_picked_pack_icon_keeps_its_decor_unless_changed() {
        let picked = face_of(DOORS, &params(&[("icon", Value::from(PICKED_ID))]));
        let FacePicture::Pack { name, decor, .. } = &picked.picture else {
            panic!("a pack icon: {:?}", picked.picture);
        };
        assert_eq!(name, "nav.comms");
        assert_eq!((decor.frame, decor.look), (Frame::Full, Look::Highlight));
        let changed = face_of(
            DOORS,
            &params(&[
                ("icon", Value::from(PICKED_ID)),
                ("frame", Value::from("open-left")),
                ("ornament", Value::from("brackets")),
                ("look", Value::from("plain")),
            ]),
        );
        let FacePicture::Pack { decor, .. } = &changed.picture else {
            panic!("a pack icon");
        };
        assert_eq!(
            (decor.frame, decor.ornament, decor.look),
            (Frame::OpenLeft, Ornament::Brackets, Look::Plain)
        );
        assert_ne!(changed.tile_version(), picked.tile_version());
        assert!(changed.render_for_tile(&faces()).is_ok());
    }

    #[test]
    fn without_a_pick_the_action_shows_its_own_pack_face() {
        let doors = face_of(DOORS, &Map::new());
        assert!(matches!(
            &doors.picture,
            FacePicture::Pack { name, .. } if name == "cockpit.doors-lock"
        ));
        // The pack draws this one as text, as written.
        let chat = face_of(CHAT, &Map::new());
        let FacePicture::Label {
            text, mode, decor, ..
        } = &chat.picture
        else {
            panic!("a text: {:?}", chat.picture);
        };
        assert_eq!((text.as_str(), mode.as_str()), ("CHAT\nFOCUS", "none"));
        assert!(decor.is_some());
        assert!(chat.render_for_tile(&faces()).is_ok());
        // An action the pack has nothing for: its name.
        let other = face_of("default::no_such_action", &Map::new());
        assert!(matches!(
            other.picture,
            FacePicture::Label { decor: None, .. }
        ));
    }

    #[test]
    fn a_title_beats_the_table_and_an_icon_beats_a_title() {
        let titled = face_of(DOORS, &params(&[("title", Value::from("SHUT"))]));
        assert!(matches!(&titled.picture, FacePicture::Label { text, .. } if text == "SHUT"));
        let both = face_of(
            DOORS,
            &params(&[
                ("title", Value::from("SHUT")),
                ("icon", Value::from(PICKED_ID)),
            ]),
        );
        assert!(matches!(both.picture, FacePicture::Pack { .. }));
        // A frame on a plain text draws it in the pack's look.
        let framed = face_of(
            DOORS,
            &params(&[("title", Value::from("SHUT")), ("look", Value::from("on"))]),
        );
        assert!(matches!(
            framed.picture,
            FacePicture::Label { decor: Some(d), .. } if d.look == Look::On
        ));
    }

    #[test]
    fn an_icon_of_another_pack_is_passed_on() {
        let other = "11111111-2222-4333-8444-555555555555";
        let face = face_of(DOORS, &params(&[("icon", Value::from(other))]));
        assert_eq!(
            face.picture,
            FacePicture::Library(IconRef::icon_pack(other))
        );
        assert!(matches!(face.snapshot(), IconSnapshot::Reference { .. }));
    }

    #[test]
    fn on_fills_a_plain_face_and_on_pictures_win() {
        let doors = face_of(DOORS, &Map::new()).filled();
        assert!(matches!(
            doors.picture,
            FacePicture::Pack { decor, .. } if decor.look == Look::On
        ));
        let gear = table_faces("spaceship_movement::v_toggle_landing_system").unwrap();
        let faces = faces();
        let pick = |on| match FaceSource::from_table(&faces, gear, on, &FaceOverrides::default())
            .unwrap()
            .picture
        {
            FacePicture::Pack { name, .. } => name,
            other => panic!("a pack icon: {other:?}"),
        };
        assert_eq!(pick(false), "flight.gear-up");
        assert_eq!(pick(true), "flight.gear-down");
    }

    #[test]
    fn icons_and_texts_share_one_background() {
        let icon = face_of(DOORS, &Map::new());
        let text = face_of("default::no_such_action", &Map::new());
        assert_eq!(icon.background, "#000000");
        assert_eq!(text.background, icon.background);
    }

    #[test]
    fn brackets_box_words_of_a_title_but_not_of_a_game_name() {
        let text_of = |face: FaceSource| match face.picture {
            FacePicture::Label { text, .. } => text,
            other => panic!("a text: {other:?}"),
        };
        let titled = face_of(DOORS, &params(&[("title", Value::from("[SHUT] ALL"))]));
        assert_eq!(text_of(titled), "[SHUT] ALL");

        let mut vr = action("hmd_toggle");
        vr.label_key = "@vr".into();
        let bindings = LoadedBindings {
            locale: sc_core::LocaleMap::parse_utf8_bom("vr=[Experimental] VR - Toggle".as_bytes())
                .unwrap(),
            ..LoadedBindings::default()
        };
        let named = FaceSource::for_action(
            &faces(),
            &bindings,
            "default::hmd_toggle",
            &vr,
            &FaceOverrides::default(),
        );
        assert_eq!(text_of(named), "(Experimental) VR - Toggle");
    }

    #[test]
    fn an_edited_user_file_changes_the_version() {
        let dir = std::env::temp_dir().join(format!("sc-faces-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("styles")).unwrap();
        let version = |bg: &str| {
            std::fs::write(dir.join("styles/neon.toml"), format!("bg = \"{bg}\"")).unwrap();
            let mut faces = faces();
            faces.kit = Arc::new(FaceKit::load(Some(&dir)));
            let overrides = FaceOverrides {
                title: "SHUT",
                style: "neon",
                ..FaceOverrides::default()
            };
            FaceSource::chosen(&faces, &overrides).unwrap().version()
        };
        let versions = [version("#00000000"), version("#11111100")];
        let again = version("#00000000");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_ne!(versions[0], versions[1]);
        assert_eq!(versions[0], again);
    }

    #[test]
    fn a_dimmed_or_lit_face_has_its_own_version() {
        let plain = face_of(DOORS, &Map::new());
        assert_ne!(plain.clone().dimmed().tile_version(), plain.tile_version());
        // Not available must not pass for off.
        assert_ne!(
            plain.clone().faint().tile_version(),
            plain.clone().dimmed().tile_version()
        );
        let lit = plain.clone().lit(&faces());
        assert_eq!(lit.background, DEFAULT_BACKGROUND_ON);
        assert_ne!(lit.tile_version(), plain.tile_version());
    }
}

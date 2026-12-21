//! Key faces: the picture a button shows.
//!
//! Either a picture of the bundled icon pack ([`pack`]) with the frame and
//! look drawn around it ([`decor`]), or a label rendered with the OSD font in
//! a key style, abbreviated to fit by a label mode. Platform-neutral:
//! everything ends in PNG bytes.
//!
//! User additions live in one directory the plugin chooses:
//!
//! | Path | Content |
//! |------|---------|
//! | `fonts/*.ttf`, `*.otf` | fonts, by file stem |
//! | `styles/*.toml` | [`KeyStyle`]s |
//! | `labels/*.toml` | [`LabelMode`]s, id from the file stem |
//! | `abbreviations.toml` | additions to the abbreviation table |

pub mod abbreviations;
pub mod decor;
pub mod label_mode;
mod layout;
pub mod pack;
pub mod style;
mod words;

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use serde::de::DeserializeOwned;
pub use streamdeck_render::Color;
use streamdeck_render::{
    Canvas, FontHandle, FontRegistry, TextLine, TextOptions, VAlign, measure_line,
};
use tracing::{debug, info, warn};

use self::abbreviations::AbbreviationTable;
use self::decor::{Decor, Painter, overlay};
use self::label_mode::{LabelContext, LabelMode};
use self::layout::{BoxedLine, PackGrid, fit_text, multiline_layout};
use self::style::KeyStyle;

/// Pixels per side of a rendered face.
pub const FACE_SIZE: u32 = 144;

const DEFAULT_FONT: &[u8] = include_bytes!("../../assets/fonts/UAV-OSD-Sans-Mono.ttf");
const DEFAULT_STYLE: &str = "default";
const DEFAULT_MODE: &str = "smart";

/// Fonts, styles, label modes and abbreviations: what rendering needs.
pub struct FaceKit {
    default_font: FontHandle,
    fonts: HashMap<String, FontHandle>,
    /// `(id, name)` in listing order, the embedded font first.
    font_names: Vec<(String, String)>,
    styles: Vec<KeyStyle>,
    modes: Vec<LabelMode>,
    abbreviations: AbbreviationTable,
    fingerprint: u64,
}

impl FaceKit {
    /// The built-in fonts, styles, modes and abbreviations only.
    pub fn builtin() -> Self {
        let default_font = FontRegistry::new()
            .load_bytes("default", DEFAULT_FONT)
            .expect("the embedded font loads");
        Self {
            fonts: HashMap::from([("default".to_string(), default_font.clone())]),
            font_names: vec![("default".into(), "Default (Mono)".into())],
            default_font,
            styles: style::builtins(),
            modes: label_mode::builtins(),
            abbreviations: AbbreviationTable::builtin(),
            fingerprint: fingerprint(&[]),
        }
    }

    /// The built-ins plus what `user_dir` adds. A file that does not load
    /// is logged and skipped; a user entry with a built-in's id replaces it.
    pub fn load(user_dir: Option<&Path>) -> Self {
        let mut kit = Self::builtin();
        kit.abbreviations = AbbreviationTable::load(user_dir);
        let Some(dir) = user_dir else {
            return kit;
        };
        kit.fingerprint = fingerprint(&user_files(dir));
        kit.load_fonts(&dir.join("fonts"));
        for mut style in load_toml_dir::<KeyStyle>(&dir.join("styles")) {
            if style.item.id.is_empty() {
                style.item.id = style.stem.clone();
            }
            if style.item.name.is_empty() {
                style.item.name = style.item.id.clone();
            }
            replace_or_push(&mut kit.styles, style.item, |s| &s.id);
        }
        for mut mode in load_toml_dir::<LabelMode>(&dir.join("labels")) {
            mode.item.id = mode.stem;
            if mode.item.name.is_empty() {
                mode.item.name = mode.item.id.clone();
            }
            replace_or_push(&mut kit.modes, mode.item, |m| &m.id);
        }
        info!(
            fonts = kit.font_names.len(),
            styles = kit.styles.len(),
            modes = kit.modes.len(),
            "faces ready"
        );
        kit
    }

    fn load_fonts(&mut self, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            debug!(path = %dir.display(), "no user fonts");
            return;
        };
        let mut registry = FontRegistry::new();
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let is_font = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"));
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_font {
                continue;
            }
            match registry.load_file(stem, &path) {
                Ok(handle) => {
                    self.fonts.insert(stem.to_string(), handle);
                    self.font_names
                        .push((stem.to_string(), stem.replace(['-', '_'], " ")));
                }
                Err(e) => warn!(path = %path.display(), "font not loaded: {e}"),
            }
        }
    }

    /// Stands for the user files the kit was loaded from: the same files give
    /// the same value on every start, an edited one another.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// `(id, name)` of every font, for a picker.
    pub fn fonts(&self) -> &[(String, String)] {
        &self.font_names
    }

    pub fn styles(&self) -> &[KeyStyle] {
        &self.styles
    }

    pub fn modes(&self) -> &[LabelMode] {
        &self.modes
    }

    /// The style `id`, else the default style.
    pub fn style(&self, id: &str) -> &KeyStyle {
        self.styles
            .iter()
            .find(|s| s.id == id)
            .or_else(|| self.styles.iter().find(|s| s.id == DEFAULT_STYLE))
            .unwrap_or(&self.styles[0])
    }

    /// The label mode `id`, else Smart.
    pub fn mode(&self, id: &str) -> &LabelMode {
        self.modes
            .iter()
            .find(|m| m.id == id)
            .or_else(|| self.modes.iter().find(|m| m.id == DEFAULT_MODE))
            .unwrap_or(&self.modes[0])
    }

    /// The font `id`, else the embedded OSD font.
    pub fn font(&self, id: &str) -> FontHandle {
        self.fonts
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.default_font.clone())
    }

    /// `font`, or the style's font when that is empty.
    fn font_for(&self, style: &KeyStyle, font: &str) -> FontHandle {
        self.font(if font.is_empty() { &style.font } else { font })
    }

    /// The label text after `mode` (uppercase, abbreviations, …), with a
    /// literal `\n` made a line break.
    fn label_text(
        &self,
        text: &str,
        style: &KeyStyle,
        mode: &LabelMode,
        font: &FontHandle,
    ) -> String {
        let lctx = LabelContext {
            abbrevs: &self.abbreviations,
            font,
            style,
        };
        label_mode::apply(mode, &text.replace("\\n", "\n"), &lctx)
    }

    /// Render `text` as a PNG face. `font` overrides the style's font when
    /// not empty. A literal `\n` in `text` breaks the line, and a word in
    /// square brackets gets a box (`SET\n[SLV]\nMODE`).
    pub fn render_label(
        &self,
        text: &str,
        style: &KeyStyle,
        mode: &LabelMode,
        font: &str,
    ) -> Result<Vec<u8>> {
        let font = self.font_for(style, font);
        let text = self.label_text(text, style, mode, &font);
        let (size, lines) = fit_text(&font, &text, style);

        let mut canvas = Canvas::new(FACE_SIZE, FACE_SIZE);
        let (fill, border) = style.fill_and_border();
        canvas.fill(fill);
        canvas.draw_border(&border);

        let boxed = BoxedLine::parse_all(&lines);
        if boxed.iter().any(|l| !l.boxes.is_empty()) {
            let mut img = canvas_image(canvas)?;
            draw_on_grid(&mut img, &boxed, &font, style)?;
            return encode_png(&img);
        }
        let options = TextOptions::new(font, size).color(style.text_color);
        if text.contains('\n') {
            let (first, spacing) = multiline_layout(lines.len(), size, style.line_height);
            for (i, line) in lines.into_iter().enumerate() {
                let baseline = VAlign::Baseline(first + i as f32 * spacing);
                canvas.draw_text(&[line], &options.clone().v_align(baseline))?;
            }
        } else {
            canvas.draw_text(&lines, &options)?;
        }
        Ok(canvas.finish().to_png_bytes()?)
    }

    /// Render `text` in the look the SCK3 pack draws: as [`Self::render_label`],
    /// but `decor` adds the frame, an ornament and the on or highlight look in
    /// place of the style's border. The frame sits where the pack's icons have
    /// it, so the face is padded like an icon, not like a label.
    pub fn render_decorated(
        &self,
        text: &str,
        style: &KeyStyle,
        mode: &LabelMode,
        font: &str,
        decor: &Decor,
    ) -> Result<Vec<u8>> {
        let font = self.font_for(style, font);
        let text = self.label_text(text, style, mode, &font);
        let (_, lines) = fit_text(&font, &text, style);

        let mut img = RgbaImage::from_pixel(FACE_SIZE, FACE_SIZE, rgba(style.bg));
        draw_decor(&mut img, style.text_color, decor);
        draw_on_grid(&mut img, &BoxedLine::parse_all(&lines), &font, style)?;
        encode_png(&img)
    }
}

/// Draw `lines` and their boxes the way the pack does.
fn draw_on_grid(
    img: &mut RgbaImage,
    lines: &[BoxedLine],
    font: &FontHandle,
    style: &KeyStyle,
) -> Result<()> {
    let grid = PackGrid::fit(font, lines, style);
    let mut painter = Painter::new(img, style.text_color);
    let mut canvas = Canvas::new(FACE_SIZE, FACE_SIZE);
    for (line, baseline) in lines.iter().zip(grid.baselines(lines)) {
        let measure = |text: &str| measure_line(font, grid.size, text);
        let width_px = measure(&line.text);
        let start = (FACE_SIZE as f32 - width_px) / 2.0;
        for &(a, b) in &line.boxes {
            let x0 = start + measure(&line.text[..a]);
            let x1 = start + measure(&line.text[..b]);
            let centre = (x0 + x1) / 2.0;
            let half = grid.box_half(line, x1 - x0);
            painter.word_box(
                centre - half,
                baseline - grid.cap - grid.pad,
                centre + half,
                baseline + grid.pad,
            );
        }
        canvas.draw_text(
            &[TextLine {
                text: line.text.clone(),
                width_px,
            }],
            &TextOptions::new(font.clone(), grid.size)
                .color(style.text_color)
                .v_align(VAlign::Baseline(baseline)),
        )?;
    }
    overlay(img, &canvas_image(canvas)?);
    Ok(())
}

/// The canvas as an image to draw on; it only gives out PNG bytes.
fn canvas_image(canvas: Canvas) -> Result<RgbaImage> {
    Ok(image::load_from_memory(&canvas.finish().to_png_bytes()?)
        .context("decode canvas")?
        .to_rgba8())
}

/// A picture from the pack (any image type) on what `decor` draws: the on
/// fill or glow under it, the frame and ornament with it, in `color`. The
/// picture is scaled to the face and tinted with `color` (the pack's pictures
/// are white); it should carry no frame of its own.
pub fn decorate_image(picture: &[u8], color: Color, decor: &Decor) -> Result<Vec<u8>> {
    let mut picture = image::load_from_memory(picture)
        .context("decode picture")?
        .resize_exact(FACE_SIZE, FACE_SIZE, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let tint = [color.r, color.g, color.b];
    for pixel in picture.pixels_mut() {
        for (channel, t) in pixel.0.iter_mut().zip(tint) {
            *channel = ((u16::from(*channel) * u16::from(t)) / 255) as u8;
        }
    }
    let mut img = decor_image(FACE_SIZE, color, decor);
    overlay(&mut img, &picture);
    encode_png(&img)
}

/// Only what `decor` adds, on a transparent `size`×`size` PNG: what the pack builder takes
/// out of a picture, so the plugin's own frame, glow and ornaments are not drawn twice.
pub fn decor_layer(size: u32, color: Color, decor: &Decor) -> Result<Vec<u8>> {
    encode_png(&decor_image(size, color, decor))
}

fn decor_image(size: u32, color: Color, decor: &Decor) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    draw_decor(&mut img, color, decor);
    img
}

fn draw_decor(img: &mut RgbaImage, color: Color, decor: &Decor) {
    let mut painter = Painter::new(img, color);
    painter.look(decor);
    painter.lines(decor);
}

fn rgba(c: Color) -> Rgba<u8> {
    Rgba([c.r, c.g, c.b, c.a])
}

fn encode_png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// What the rounded corner of a tile with Macro Deck's default radius (22 of
/// a 120-unit tile) cuts off along the diagonal: `r * (1 - 1/√2) / 120`.
///
/// Macro Deck's own safe area (`UiWidgetSafeArea`) is `max(12, …)`; the 12 is
/// breathing room for text and controls. A picture with its own rounded frame
/// only needs the corner cleared, and 10 % made the SCK3 icons look small.
pub const TILE_SAFE_AREA: f32 = 22.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 120.0;

/// The margin for a text rendered in `style`. The SCK3 icons keep their frame 4
/// of 288 px off the edge, the SCK3 style draws it on the edge: a little more
/// margin makes a text's frame as large as an icon's next to it.
pub fn text_margin(style: &KeyStyle) -> f32 {
    let inset = if style.id == "sck3" { 4.0 / 288.0 } else { 0.0 };
    TILE_SAFE_AREA + (1.0 - 2.0 * TILE_SAFE_AREA) * inset
}

/// `face` (any image type) as a PNG drawn at `opacity` (0 to 1): the look of
/// something switched off.
pub fn dim_face(face: &[u8], opacity: f32) -> Result<Vec<u8>> {
    let mut img = image::load_from_memory(face)
        .context("decode face")?
        .to_rgba8();
    let opacity = opacity.clamp(0.0, 1.0);
    for pixel in img.pixels_mut() {
        pixel.0[3] = (f32::from(pixel.0[3]) * opacity).round() as u8;
    }
    encode_png(&img)
}

/// `face` (PNG, JPEG, WebP or GIF) shrunk by `margin` of its edge on every
/// side, on `background` (`None`: transparent) up to the edge, as a PNG of the
/// same size.
///
/// For a face Macro Deck draws as a tile's whole background (an action's
/// icon on its Action Button): the tile's rounded corners clip anything drawn
/// near the edge. A tile drawn by the plugin pads its own tree instead.
pub fn pad_for_tile(face: &[u8], margin: f32, background: Option<Color>) -> Result<Vec<u8>> {
    use image::{GenericImageView, imageops};

    let img = image::load_from_memory(face).context("decode face")?;
    let (w, h) = img.dimensions();
    let side = w.max(h).max(FACE_SIZE);
    let inner = ((side as f32) * (1.0 - 2.0 * margin.clamp(0.0, 0.4))).round() as u32;
    let scaled = img.resize(inner, inner, imageops::FilterType::Lanczos3);
    let (sw, sh) = scaled.dimensions();
    let fill = background.map_or(Rgba([0; 4]), rgba);
    let mut canvas = RgbaImage::from_pixel(side, side, fill);
    imageops::overlay(
        &mut canvas,
        &scaled.to_rgba8(),
        i64::from((side - sw) / 2),
        i64::from((side - sh) / 2),
    );
    if background.is_some_and(|c| c.a == 255) {
        // Blending rounds some pixels down to 254.
        canvas.pixels_mut().for_each(|p| p.0[3] = 255);
    }
    encode_png(&canvas)
}

// ── User files ──────────────────────────────────────────────────────────────

/// Every file in `user_dir` a kit may load, sorted.
fn user_files(user_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = ["fonts", "styles", "labels"]
        .iter()
        .filter_map(|folder| std::fs::read_dir(user_dir.join(folder)).ok())
        .flat_map(|entries| entries.flatten().map(|e| e.path()))
        .collect();
    files.push(user_dir.join("abbreviations.toml"));
    files.sort();
    files
}

/// A value for the names and contents of `files`; one that cannot be read
/// does not count. The hasher has fixed keys, so it is stable between runs.
fn fingerprint(files: &[PathBuf]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for file in files {
        if let Ok(bytes) = std::fs::read(file) {
            (file, bytes).hash(&mut hasher);
        }
    }
    hasher.finish()
}

struct Loaded<T> {
    item: T,
    stem: String,
}

/// Every `.toml` file in `dir` that parses as `T`, sorted by file name.
fn load_toml_dir<T: DeserializeOwned>(dir: &Path) -> Vec<Loaded<T>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        debug!(path = %dir.display(), "no user files");
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let stem = path.file_stem()?.to_string_lossy().to_string();
            let parsed = std::fs::read_to_string(&path)
                .map_err(anyhow::Error::from)
                .and_then(|text| Ok(toml::from_str::<T>(&text)?));
            match parsed {
                Ok(item) => Some(Loaded { item, stem }),
                Err(e) => {
                    warn!(path = %path.display(), "skipped: {e}");
                    None
                }
            }
        })
        .collect()
}

fn replace_or_push<T>(items: &mut Vec<T>, item: T, id: impl Fn(&T) -> &String) {
    match items.iter().position(|i| id(i) == id(&item)) {
        Some(pos) => items[pos] = item,
        None => items.push(item),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_a_png_face() {
        let kit = FaceKit::builtin();
        let png = kit
            .render_label(
                "Toggle Power Plant",
                kit.style("sck3"),
                kit.mode("smart"),
                "",
            )
            .unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (FACE_SIZE, FACE_SIZE));
    }

    #[test]
    fn smart_mode_uppercases_and_abbreviates_to_fit() {
        assert_eq!(
            smart_text("Remote Turret Configuration"),
            "REMOTE TURRET CFG"
        );
    }

    #[test]
    fn a_written_line_break_stays_when_abbreviated() {
        assert_eq!(
            smart_text("Remote Turret\\nConfiguration"),
            "RMTE TURT\nCFG"
        );
        assert_eq!(
            smart_text("Remote Turret\\n[Configuration]"),
            "RMTE TURT\n[CFG]"
        );
    }

    fn smart_text(text: &str) -> String {
        let kit = FaceKit::builtin();
        kit.label_text(text, kit.style("sck3"), kit.mode("smart"), &kit.font(""))
    }

    #[test]
    fn a_plain_label_draws_a_box_on_the_styles_own_look() {
        let kit = FaceKit::builtin();
        for id in ["default", "sck3"] {
            let style = kit.style(id);
            let png = kit
                .render_label("[CPLD]", style, kit.mode("smart"), "")
                .unwrap();
            let img = image::load_from_memory(&png).unwrap().to_rgba8();
            let row: Vec<u8> = (20..30).map(|x| img.get_pixel(x, 72).0[0]).collect();
            assert!(row.contains(&255), "{id}: box edge near x 25: {row:?}");
            assert_eq!(*img.get_pixel(12, 72), rgba(style.bg), "{id}");
        }
    }

    #[test]
    fn padding_keeps_the_size_and_clears_the_edge() {
        let kit = FaceKit::builtin();
        let face = kit
            .render_label("Power", kit.style("sck3"), kit.mode("smart"), "")
            .unwrap();
        let padded = pad_for_tile(&face, TILE_SAFE_AREA, None).unwrap();
        let img = image::load_from_memory(&padded).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (FACE_SIZE, FACE_SIZE));
        let margin = (FACE_SIZE as f32 * TILE_SAFE_AREA) as u32 - 1;
        for (x, y, px) in img.enumerate_pixels() {
            let in_margin =
                x < margin || y < margin || x >= FACE_SIZE - margin || y >= FACE_SIZE - margin;
            if in_margin {
                assert_eq!(px.0[3], 0, "pixel {x},{y} in the margin is drawn");
            }
        }
    }

    #[test]
    fn a_background_fills_the_tile_to_its_edge() {
        let kit = FaceKit::builtin();
        let face = kit
            .render_label("Power", kit.style("sck3"), kit.mode("smart"), "")
            .unwrap();
        let padded = pad_for_tile(&face, TILE_SAFE_AREA, Some(Color::BLACK)).unwrap();
        let img = image::load_from_memory(&padded).unwrap().to_rgba8();
        assert!(img.pixels().all(|p| p.0[3] == 255), "nothing shows through");
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 0, 255]);
    }

    #[test]
    fn a_decorated_face_draws_frame_box_and_fill() {
        let kit = FaceKit::builtin();
        let decor = Decor {
            look: decor::Look::On,
            ..Decor::default()
        };
        let png = kit
            .render_decorated("[CPLD]", kit.style("sck3"), kit.mode("none"), "", &decor)
            .unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (FACE_SIZE, FACE_SIZE));
        // The frame at the pack's place, the on fill inside, nothing outside.
        assert_eq!(img.get_pixel(3, 72).0, [255, 255, 255, 255]);
        assert_eq!(img.get_pixel(12, 72).0, [127, 127, 127, 255]);
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        // The pack's box for CPLD spans 49 to 238 of 288: its left edge.
        let row: Vec<u8> = (20..30).map(|x| img.get_pixel(x, 72).0[0]).collect();
        assert!(row.contains(&255), "box edge near x 25: {row:?}");
    }

    #[test]
    fn unknown_ids_fall_back() {
        let kit = FaceKit::builtin();
        assert_eq!(kit.style("nope").id, "default");
        assert_eq!(kit.mode("nope").id, "smart");
    }

    #[test]
    fn user_files_add_and_replace() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("styles")).unwrap();
        std::fs::write(
            dir.path().join("styles/neon.toml"),
            "name = \"Neon\"\nbg = \"#ff00ff\"\n",
        )
        .unwrap();
        std::fs::create_dir(dir.path().join("labels")).unwrap();
        std::fs::write(
            dir.path().join("labels/smart.toml"),
            "name = \"My smart\"\nsteps = [{ type = \"uppercase\" }]\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("styles/broken.toml"), "bg = 3").unwrap();

        let kit = FaceKit::load(Some(dir.path()));
        assert_eq!(kit.style("neon").name, "Neon");
        assert_eq!(kit.mode("smart").name, "My smart");
        assert_eq!(kit.modes().len(), label_mode::builtins().len());
        assert!(kit.styles().iter().all(|s| s.id != "broken"));
    }

    #[test]
    fn a_style_file_without_an_id_goes_by_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let styles = dir.path().join("styles");
        std::fs::create_dir(&styles).unwrap();
        // `accent` is a field styles once had: such a file still loads.
        std::fs::write(
            styles.join("neon.toml"),
            "bg = \"#ff00ff\"\naccent = \"#00ff00\"\n",
        )
        .unwrap();
        std::fs::write(styles.join("night.toml"), "max_lines = 2\n").unwrap();

        let kit = FaceKit::load(Some(dir.path()));
        let listed: Vec<(&str, &str)> = kit
            .styles()
            .iter()
            .map(|s| (s.id.as_str(), s.name.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("default", "Default"),
                ("sck3", "SCK3"),
                ("neon", "neon"),
                ("night", "night")
            ]
        );
        let builtin = style::style_default();
        assert_eq!(kit.style("default").bg, builtin.bg);
        assert_eq!(kit.style("neon").bg, Color::rgba(255, 0, 255, 255));
        // The rest is as in the Default style.
        assert_eq!(kit.style("night").bg, builtin.bg);
        assert_eq!(kit.style("night").max_width, builtin.max_width);

        std::fs::write(styles.join("own.toml"), "id = \"default\"\nmax_lines = 1").unwrap();
        let kit = FaceKit::load(Some(dir.path()));
        assert_eq!(kit.style("default").max_lines, 1);
    }

    #[test]
    fn the_fingerprint_follows_the_user_files() {
        let dir = tempfile::tempdir().unwrap();
        let of = || FaceKit::load(Some(dir.path())).fingerprint();
        let none = of();
        assert_eq!(none, FaceKit::builtin().fingerprint());
        let mut seen = vec![none];
        for (file, text) in [
            ("styles/neon.toml", "bg = \"#ff00ff\""),
            ("styles/neon.toml", "bg = \"#ff00fe\""),
            ("labels/short.toml", "steps = [{ type = \"abbreviate\" }]"),
            ("abbreviations.toml", "[words]\nPOWER = \"PW\""),
            ("fonts/mine.ttf", "not a font"),
        ] {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
            let now = of();
            assert_eq!(now, of(), "stable");
            assert!(!seen.contains(&now), "{file} changes it");
            seen.push(now);
        }
    }
}

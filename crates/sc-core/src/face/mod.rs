//! Key faces: the picture a button shows.
//!
//! Either an icon file from the user's icon folder (the SCK3 pack draws the
//! label into its icons), or a label rendered with the OSD font in a key
//! style, abbreviated to fit by a label mode. Platform-neutral: everything
//! ends in PNG bytes.
//!
//! User additions live in one directory the plugin chooses (the Stream Deck
//! plugin used `%APPDATA%/icu.veelume.starcitizen`):
//!
//! | Path | Content |
//! |------|---------|
//! | `fonts/*.ttf`, `*.otf` | fonts, by file stem |
//! | `styles/*.toml` | [`KeyStyle`]s |
//! | `labels/*.toml` | [`LabelMode`]s, id from the file stem |
//! | `abbreviations.toml` | additions to the abbreviation table |

pub mod abbreviations;
pub mod decor;
pub mod icons;
pub mod label_mode;
pub mod style;

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use serde::de::DeserializeOwned;
pub use streamdeck_render::Color;
use streamdeck_render::{
    Canvas, FontHandle, FontRegistry, TextLine, TextOptions, VAlign, WrapOptions, measure_line,
    wrap_text,
};
use tracing::{debug, info, warn};

use self::abbreviations::AbbreviationTable;
use self::decor::{
    BOX_MIN_HALF, BOX_PAD, Decor, PACK, PACK_ADVANCE, PACK_CAP, PACK_PITCH, Painter, overlay,
};
use self::label_mode::{LabelContext, LabelMode};
use self::style::KeyStyle;

/// Pixels per side of a rendered face.
pub const FACE_SIZE: u32 = 144;
/// The most bytes Macro Deck takes for one UI resource.
pub const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;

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

    /// The label text after `mode` (uppercase, abbreviations, …), without
    /// drawing it.
    pub fn label_text(&self, text: &str, style: &KeyStyle, mode: &LabelMode, font: &str) -> String {
        let font = self.font(if font.is_empty() { &style.font } else { font });
        let lctx = self.label_context(style, &font);
        label_mode::apply(mode, &text.replace("\\n", "\n"), &lctx)
    }

    /// Render `text` as a PNG face. `font` overrides the style's font when
    /// not empty. A literal `\n` in `text` breaks the line.
    pub fn render_label(
        &self,
        text: &str,
        style: &KeyStyle,
        mode: &LabelMode,
        font: &str,
    ) -> Result<Vec<u8>> {
        let font = self.font(if font.is_empty() { &style.font } else { font });
        let lctx = self.label_context(style, &font);
        let text = label_mode::apply(mode, &text.replace("\\n", "\n"), &lctx);

        let mut canvas = Canvas::new(FACE_SIZE, FACE_SIZE);
        let (fill, border) = style.fill_and_border();
        canvas.fill(fill);
        canvas.draw_border(&border);

        if text.contains('\n') {
            // Explicit lines: one size that fits every line on its own.
            let raw_lines: Vec<&str> = text.split('\n').collect();
            let size = fit_all_lines(&font, &raw_lines, style);
            let (first, spacing) = multiline_layout(raw_lines.len(), size, style.line_height);
            for (i, line) in raw_lines.iter().enumerate() {
                let wrapped = wrap_text(
                    &font,
                    size,
                    line,
                    &WrapOptions {
                        max_width: style.max_width,
                        max_lines: 1,
                    },
                );
                if !wrapped.is_empty() {
                    let baseline = first + i as f32 * spacing;
                    canvas.draw_text(
                        &wrapped,
                        &TextOptions::new(font.clone(), size)
                            .color(style.text_color)
                            .v_align(VAlign::Baseline(baseline)),
                    )?;
                }
            }
        } else {
            let (size, lines) = fit_wrapped(&font, &text, style);
            if !lines.is_empty() {
                canvas.draw_text(
                    &lines,
                    &TextOptions::new(font, size).color(style.text_color),
                )?;
            }
        }
        Ok(canvas.finish().to_png_bytes()?)
    }

    /// Render `text` in the look the SCK3 pack draws: `decor` adds the frame,
    /// an ornament and the on or highlight look, and a word in square
    /// brackets gets a box (`SET\n[SLV]\nMODE`). A literal `\n` breaks the
    /// line. The frame sits where the pack's icons have it, so the face is
    /// padded like an icon, not like a label.
    pub fn render_decorated(
        &self,
        text: &str,
        style: &KeyStyle,
        mode: &LabelMode,
        font: &str,
        decor: &Decor,
    ) -> Result<Vec<u8>> {
        let font = self.font(if font.is_empty() { &style.font } else { font });
        let lctx = self.label_context(style, &font);
        let text = label_mode::apply(mode, &text.replace("\\n", "\n"), &lctx);
        let raw: Vec<String> = if text.contains('\n') {
            text.split('\n').map(str::to_string).collect()
        } else {
            fit_wrapped(&font, &text, style)
                .1
                .into_iter()
                .map(|l| l.text)
                .collect()
        };
        let lines: Vec<BoxedLine> = raw.iter().map(|l| BoxedLine::parse(l)).collect();
        let grid = PackGrid::fit(&font, &lines, style);
        let baselines = grid.baselines(&lines);

        let mut img = RgbaImage::from_pixel(FACE_SIZE, FACE_SIZE, rgba(style.bg));
        let mut canvas = Canvas::new(FACE_SIZE, FACE_SIZE);
        {
            let mut painter = Painter::new(&mut img, style.text_color);
            painter.look(decor);
            painter.lines(decor);
            let size = grid.size;
            for (line, &baseline) in lines.iter().zip(&baselines) {
                let width = measure_line(&font, size, &line.text);
                let start = (FACE_SIZE as f32 - width) / 2.0;
                for &(a, b) in &line.boxes {
                    let x0 = start + measure_line(&font, size, &line.text[..a]);
                    let x1 = start + measure_line(&font, size, &line.text[..b]);
                    let centre = (x0 + x1) / 2.0;
                    let half = ((x1 - x0) / 2.0 + grid.pad).max(grid.min_half);
                    painter.word_box(
                        centre - half,
                        baseline - grid.cap - grid.pad,
                        centre + half,
                        baseline + grid.pad,
                    );
                }
                if !line.text.trim().is_empty() {
                    canvas.draw_text(
                        &[TextLine {
                            text: line.text.clone(),
                            width_px: width,
                        }],
                        &TextOptions::new(font.clone(), size)
                            .color(style.text_color)
                            .v_align(VAlign::Baseline(baseline)),
                    )?;
                }
            }
        }
        let text_layer = image::load_from_memory(&canvas.finish().to_png_bytes()?)
            .context("decode text")?
            .to_rgba8();
        overlay(&mut img, &text_layer);
        encode_png(&img)
    }

    fn label_context<'a>(&'a self, style: &KeyStyle, font: &'a FontHandle) -> LabelContext<'a> {
        LabelContext {
            abbrevs: &self.abbreviations,
            font,
            max_width: style.max_width,
            max_lines: style.max_lines,
            font_size_max: style.font_size_max,
            font_size_min: style.font_size_min,
            font_size_step: style.font_size_step,
        }
    }
}

/// An icon file's bytes as a face, unchanged: Macro Deck scales it.
pub fn icon_face(path: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    anyhow::ensure!(
        bytes.len() <= MAX_IMAGE_BYTES,
        "{} is larger than 2 MiB",
        path.display()
    );
    Ok(bytes)
}

/// A picture from the pack (any image type) on what `decor` draws: the on
/// fill or glow under it, the frame and ornament with it, in `color`. The
/// picture is scaled to the face; it should carry no frame of its own.
pub fn decorate_image(picture: &[u8], color: Color, decor: &Decor) -> Result<Vec<u8>> {
    let picture = image::load_from_memory(picture)
        .context("decode picture")?
        .resize_exact(FACE_SIZE, FACE_SIZE, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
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
    let mut painter = Painter::new(&mut img, color);
    painter.look(decor);
    painter.lines(decor);
    img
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
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// `face` (PNG, JPEG, WebP or GIF) shrunk by `margin` of its edge on every
/// side, on `background` (`None`: transparent) up to the edge, as a PNG of the
/// same size.
///
/// For a face Macro Deck draws as a tile's whole background (an action's
/// icon on its Action Button): the tile's rounded corners clip anything drawn
/// near the edge. A tile drawn by the plugin pads its own tree instead.
pub fn pad_for_tile(face: &[u8], margin: f32, background: Option<Color>) -> Result<Vec<u8>> {
    use image::{GenericImageView, ImageFormat, Rgba, RgbaImage, imageops};

    let img = image::load_from_memory(face).context("decode face")?;
    let (w, h) = img.dimensions();
    let side = w.max(h).max(FACE_SIZE);
    let inner = ((side as f32) * (1.0 - 2.0 * margin.clamp(0.0, 0.4))).round() as u32;
    let scaled = img.resize(inner, inner, imageops::FilterType::Lanczos3);
    let (sw, sh) = scaled.dimensions();
    let fill = background.map_or([0; 4], |c| [c.r, c.g, c.b, c.a]);
    let mut canvas = RgbaImage::from_pixel(side, side, Rgba(fill));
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
    let mut out = std::io::Cursor::new(Vec::new());
    canvas.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

// ── Layout ──────────────────────────────────────────────────────────────────

/// Room left for glyph overshoot the measurement misses.
const WIDTH_MARGIN: f32 = 4.0;

/// Shrink from the style's largest size until the wrapped text fits.
fn fit_wrapped(font: &FontHandle, text: &str, style: &KeyStyle) -> (f32, Vec<TextLine>) {
    let width = style.max_width - WIDTH_MARGIN;
    let opts = WrapOptions {
        max_width: width,
        max_lines: style.max_lines,
    };
    let mut size = style.font_size_max;
    loop {
        let lines = wrap_text(font, size, text, &opts);
        let fits = lines.len() <= style.max_lines && lines.iter().all(|l| l.width_px <= width);
        if fits || size <= style.font_size_min {
            return (size, lines);
        }
        size = (size - style.font_size_step).max(style.font_size_min);
    }
}

/// Shrink until every line fits on its own.
fn fit_all_lines(font: &FontHandle, lines: &[&str], style: &KeyStyle) -> f32 {
    let width = style.max_width - WIDTH_MARGIN;
    let mut size = style.font_size_max;
    loop {
        if lines.iter().all(|l| measure_line(font, size, l) <= width) || size <= style.font_size_min
        {
            return size;
        }
        size = (size - style.font_size_step).max(style.font_size_min);
    }
}

/// The pack's text grid at the size a face's text fits in, in face pixels.
struct PackGrid {
    size: f32,
    cap: f32,
    pitch: f32,
    pad: f32,
    min_half: f32,
}

impl PackGrid {
    /// The pack's text size, shrunk until every line fits (a boxed line with
    /// its box) in the style's width.
    fn fit(font: &FontHandle, lines: &[BoxedLine], style: &KeyStyle) -> Self {
        let k = FACE_SIZE as f32 / PACK;
        // Advance of one character per unit of size: the font is monospaced.
        let advance = measure_line(font, 100.0, "0") / 100.0;
        let pack_size = PACK_ADVANCE * k / advance;
        let width = style.max_width - WIDTH_MARGIN;
        let mut size = pack_size;
        loop {
            let grid = Self::at(size, pack_size, k);
            let fits = lines.iter().all(|l| {
                let text = measure_line(font, size, &l.text);
                let boxed = if l.boxes.is_empty() {
                    text
                } else {
                    (text + 2.0 * grid.pad).max(2.0 * grid.min_half)
                };
                boxed <= width
            });
            if fits || size <= style.font_size_min {
                return grid;
            }
            size = (size - style.font_size_step).max(style.font_size_min);
        }
    }

    fn at(size: f32, pack_size: f32, k: f32) -> Self {
        let s = k * size / pack_size;
        Self {
            size,
            cap: PACK_CAP * s,
            pitch: PACK_PITCH * s,
            pad: BOX_PAD * s,
            min_half: BOX_MIN_HALF * s,
        }
    }

    /// Each line's baseline: the pack's pitch, a box's padding added to the
    /// gap on each side of a boxed line, and the block centred with the boxes
    /// in it (a box on the first line moves the text down, as in the pack).
    fn baselines(&self, lines: &[BoxedLine]) -> Vec<f32> {
        let mut out = vec![0.0_f32];
        for pair in lines.windows(2) {
            let boxed = !pair[0].boxes.is_empty() || !pair[1].boxes.is_empty();
            let gap = self.pitch + if boxed { self.pad } else { 0.0 };
            out.push(out.last().copied().unwrap_or(0.0) + gap);
        }
        let boxed = |l: Option<&BoxedLine>| l.is_some_and(|l| !l.boxes.is_empty());
        let above = self.cap + if boxed(lines.first()) { self.pad } else { 0.0 };
        let below = if boxed(lines.last()) { self.pad } else { 0.0 };
        let block = above + out.last().copied().unwrap_or(0.0) + below;
        let first = (FACE_SIZE as f32 - block) / 2.0 + above;
        out.iter().map(|b| b + first).collect()
    }
}

/// A line with the square brackets taken out: `boxes` are the byte ranges of
/// `text` that were in brackets. An unclosed `[` stays text.
struct BoxedLine {
    text: String,
    boxes: Vec<(usize, usize)>,
}

impl BoxedLine {
    fn parse(line: &str) -> Self {
        let mut text = String::with_capacity(line.len());
        let mut boxes = Vec::new();
        let mut rest = line;
        while let Some(open) = rest.find('[') {
            let Some(close) = rest[open..].find(']') else {
                break;
            };
            text.push_str(&rest[..open]);
            let start = text.len();
            text.push_str(&rest[open + 1..open + close]);
            boxes.push((start, text.len()));
            rest = &rest[open + close + 1..];
        }
        text.push_str(rest);
        Self { text, boxes }
    }
}

/// First baseline and baseline spacing of `count` centred lines.
fn multiline_layout(count: usize, size: f32, line_height: f32) -> (f32, f32) {
    let canvas = FACE_SIZE as f32;
    if count <= 1 {
        return (canvas / 2.0 + size * 0.35, 0.0);
    }
    let spacing = size * line_height;
    let block = spacing * (count - 1) as f32;
    ((canvas - block) / 2.0 + size * 0.35, spacing)
}

// ── User files ──────────────────────────────────────────────────────────────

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
        let kit = FaceKit::builtin();
        let text = kit.label_text(
            "Remote Turret Configuration",
            kit.style("sck3"),
            kit.mode("smart"),
            "",
        );
        assert_eq!(text, text.to_uppercase());
        assert!(text.len() < "REMOTE TURRET CONFIGURATION".len(), "{text}");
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
    fn brackets_mark_boxed_words() {
        let line = BoxedLine::parse("SET [SLV] [MODE");
        assert_eq!(line.text, "SET SLV [MODE");
        assert_eq!(line.boxes, vec![(4, 7)]);
        assert_eq!(&line.text[4..7], "SLV");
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
}

//! Render the default faces of some actions of the installed build into one
//! contact sheet, and print the icons an icon picker would offer first, to
//! check label rendering and icon matching by eye.
//!
//! ```text
//! cargo run -p sc-core --example face_sheet -- <icon folder or -> <out.png> [map::action ...]
//! ```
//!
//! Each cell is the label rendered in the SCK3 style with the Smart label
//! mode (the face of a button without a chosen icon), as a tile shows it.
//! `icon=<file>` in place of an action shows that file of the icon folder,
//! `text=<text>` renders a text.

use std::path::{Path, PathBuf};

use image::{GenericImage, ImageReader, Rgba, RgbaImage, imageops};
use sc_core::face::{
    Color, FACE_SIZE, FaceKit, TILE_SAFE_AREA, icon_face, icons, pad_for_tile, text_margin,
};
use sc_core::labels::action_label;

const DEFAULT_ACTIONS: &[&str] = &[
    "spaceship_power::v_power_toggle",
    "spaceship_power::v_power_set_on",
    "spaceship_general::v_toggle_landing_system",
    "spaceship_general::v_toggle_all_doors",
    "spaceship_general::v_lock_all_doors",
    "lights_controller::v_lights",
    "spaceship_scanning::v_toggle_scan_mode",
    "spaceship_movement::v_ifcs_toggle_cruise_control",
    "seat_general::v_emergency_exit",
    "seat_general::v_eject",
    "spaceship_quantum::v_toggle_qdrive_engagement",
    "spaceship_defensive::v_weapon_countermeasure_decoy_launch",
    "spaceship_hud::v_comm_open_chat",
    "spaceship_mining::v_toggle_mining_mode",
    "player::toggle_flashlight",
    "spaceship_targeting::v_target_cycle_hostile_fwd",
];

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder: Option<PathBuf> = args
        .first()
        .filter(|f| f.as_str() != "-")
        .map(PathBuf::from);
    let out = PathBuf::from(args.get(1).map_or("faces.png", String::as_str));
    let wanted: Vec<&str> = if args.len() > 2 {
        args[2..].iter().map(String::as_str).collect()
    } else {
        DEFAULT_ACTIONS.to_vec()
    };

    let install = sc_core::sc_discovery::discover()?
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("no installation"))?;
    let loaded = sc_core::load(&install)?;
    let kit = FaceKit::load(None);
    let icon_files = folder
        .as_deref()
        .map(icons::list_icon_files)
        .unwrap_or_default();

    let mut cells = Vec::new();
    for id in wanted {
        let pad = |face: &[u8], margin| pad_for_tile(face, margin, Some(Color::BLACK));
        let tile = |face: &[u8]| pad(face, text_margin(kit.style("sck3")));
        if let Some((dir, file)) = folder.as_deref().zip(id.strip_prefix("icon=")) {
            cells.push(pad(&icon_face(&dir.join(file))?, TILE_SAFE_AREA)?);
            continue;
        }
        if let Some(text) = id.strip_prefix("text=") {
            cells.push(tile(&kit.render_label(
                text,
                kit.style("sck3"),
                kit.mode("none"),
                "",
            )?)?);
            continue;
        }
        let Some((map, action)) = id
            .split_once("::")
            .and_then(|(m, a)| loaded.bindings.find(m, a))
        else {
            println!("{id:<60} not in this build");
            continue;
        };
        let _ = map;
        let label = action_label(action, &loaded.locale);
        let (style, mode) = (kit.style("sck3"), kit.mode("smart"));
        let suggestions: Vec<String> = icons::match_icons(&action.name, &label, &icon_files)
            .into_iter()
            .take(3)
            .map(|(name, score)| format!("{name} ({score})"))
            .collect();
        println!(
            "{id:<55} {:<16} {}",
            kit.label_text(&label, style, mode, "").replace('\n', " "),
            suggestions.join(", ")
        );
        cells.push(tile(&kit.render_label(&label, style, mode, "")?)?);
    }

    write_sheet(&cells, &out)?;
    println!("wrote {}", out.display());
    Ok(())
}

/// Cells on black, 8 per row, like a Stream Deck XL.
fn write_sheet(cells: &[Vec<u8>], out: &Path) -> anyhow::Result<()> {
    const COLS: u32 = 8;
    const GAP: u32 = 12;
    let size = FACE_SIZE;
    let rows = (cells.len() as u32).div_ceil(COLS).max(1);
    let mut sheet = RgbaImage::from_pixel(
        COLS * (size + GAP) + GAP,
        rows * (size + GAP) + GAP,
        Rgba([0, 0, 0, 255]),
    );
    for (i, bytes) in cells.iter().enumerate() {
        let img = ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()?
            .decode()?
            .resize_exact(size, size, imageops::FilterType::Lanczos3)
            .to_rgba8();
        let (x, y) = (i as u32 % COLS, i as u32 / COLS);
        let mut cell = sheet.sub_image(GAP + x * (size + GAP), GAP + y * (size + GAP), size, size);
        imageops::overlay(&mut *cell, &img, 0, 0);
    }
    sheet.save(out)?;
    Ok(())
}

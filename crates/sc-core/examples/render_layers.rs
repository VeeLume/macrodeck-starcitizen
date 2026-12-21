//! Draw only what the plugin draws around an icon, white on transparent, for
//! `tools/sck3-icons/build_pack.py` to take out of the SCK3 pictures.
//!
//! ```text
//! cargo run -p sc-core --example render_layers -- <layers.json> <out dir>
//! ```
//!
//! `layers.json` is a list of `{"id", "size", "frame", "ornament", "look"}`.
//! Writes `<out dir>/<id>.png`.

use std::path::PathBuf;

use anyhow::{Context, Result};
use sc_core::face::{Color, decor::Decor, decor_layer};
use serde::Deserialize;

#[derive(Deserialize)]
struct Layer {
    id: String,
    size: u32,
    #[serde(flatten)]
    decor: Decor,
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(spec), Some(out)) = (args.next(), args.next()) else {
        anyhow::bail!("usage: render_layers <layers.json> <out dir>");
    };
    let layers: Vec<Layer> =
        serde_json::from_str(&std::fs::read_to_string(&spec).context("read layers")?)?;
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out)?;
    for layer in &layers {
        let png = decor_layer(layer.size, Color::WHITE, &layer.decor)?;
        std::fs::write(out.join(format!("{}.png", layer.id)), png)?;
    }
    Ok(())
}

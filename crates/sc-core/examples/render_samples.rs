//! Render faces the plugin draws, to compare them with the SCK3 pack.
//!
//! ```text
//! cargo run -p sc-core --example render_samples -- <samples.json> <out dir>
//! ```
//!
//! `samples.json` is a list of `{"id", "text", "image"?, "frame", "ornament",
//! "look"}`: with `image`, that picture is decorated; else `text` is drawn in
//! the SCK3 style, verbatim. With `"layer": <size>`, only the frame, look and ornament
//! are drawn, white on transparent at that size (the pack builder's masks). Writes
//! `<out dir>/<id>.png`.

use std::path::PathBuf;

use anyhow::{Context, Result};
use sc_core::face::{Color, FaceKit, decor::Decor, decor_layer, decorate_image};
use serde::Deserialize;

#[derive(Deserialize)]
struct Sample {
    id: String,
    #[serde(default)]
    text: String,
    image: Option<PathBuf>,
    layer: Option<u32>,
    #[serde(flatten)]
    decor: Decor,
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(spec), Some(out)) = (args.next(), args.next()) else {
        anyhow::bail!("usage: render_samples <samples.json> <out dir>");
    };
    let samples: Vec<Sample> =
        serde_json::from_str(&std::fs::read_to_string(&spec).context("read samples")?)?;
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out)?;
    let kit = FaceKit::builtin();
    let style = kit.style("sck3");
    let mode = kit.mode("none");
    for s in &samples {
        let png = match (&s.image, s.layer) {
            (_, Some(size)) => decor_layer(size, Color::rgba(255, 255, 255, 255), &s.decor)?,
            (Some(path), None) => {
                decorate_image(&std::fs::read(path)?, style.text_color, &s.decor)?
            }
            (None, None) => kit.render_decorated(&s.text, style, mode, "", &s.decor)?,
        };
        std::fs::write(out.join(format!("{}.png", s.id)), png)?;
    }
    println!("{} faces in {}", samples.len(), out.display());
    Ok(())
}

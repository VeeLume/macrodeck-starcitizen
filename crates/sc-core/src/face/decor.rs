//! The SCK3 look drawn by the plugin instead of shipped as pictures: the
//! rounded frame (also open on a side, to join a neighbour), the ornaments
//! (corner brackets, crosshair, diagonal corner lines, a cross), the
//! highlight glow, the grey fill of an "on" button and boxes around words.
//!
//! Every measure comes from the SCK3 pack's 288 px icons and is scaled to the
//! face, so a drawn face lines up with an icon from the pack next to it.

use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use super::Color;

/// The pack's icon size, the unit of every measure below.
pub(crate) const PACK: f32 = 288.0;
/// The pack's text: one character's advance, the cap height and the line
/// pitch (baseline to baseline). The pack uses the same OSD font.
pub(crate) const PACK_ADVANCE: f32 = 33.0;
pub(crate) const PACK_CAP: f32 = 38.0;
pub(crate) const PACK_PITCH: f32 = 52.0;
/// A box around a word: the space between the word (cap top, baseline) and
/// the box, also added to the line gap on each side of a boxed line, and the
/// least half width of a box (the pack's boxes are as wide for SLV as CPLD).
pub(crate) const BOX_PAD: f32 = 26.0;
pub(crate) const BOX_MIN_HALF: f32 = 95.0;
/// The frame's centre line, inset from the edge (the stroke runs 4.5 to 9.5).
const FRAME_INSET: f32 = 7.0;
const FRAME_HALF: f32 = 2.5;
/// The frame's corner radius, on its centre line.
const FRAME_RADIUS: f32 = 53.0;
/// The highlight glow: alpha at the frame's inner edge and how far it reaches.
const GLOW_ALPHA: f32 = 122.0;
const GLOW_REACH: f32 = 66.0;
/// The on fill: this share of the text colour.
const ON_SHADE: f32 = 0.5;
/// A box around a word: its stroke.
pub(crate) const BOX_STROKE: f32 = 4.0;

/// Which sides of the frame are drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Frame {
    None,
    #[default]
    Full,
    /// Open on the left: the button joins the one to its left.
    OpenLeft,
    OpenRight,
    OpenTop,
    OpenBottom,
    /// Left and right only (a button in a column).
    Sides,
}

/// A drawing over the face that is not text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ornament {
    #[default]
    None,
    /// Corner brackets around the text (PIN 01, AUTO TGT).
    Brackets,
    /// Corner brackets near the edge (VIEW 1, DYN ZOOM OUT).
    BracketsWide,
    /// Brackets with their corner towards the centre (AUTO ZOOM, TGT TRACK).
    BracketsIn,
    /// Brackets and ticks from the edge to them (LOCK 01).
    Crosshair,
    /// Short diagonal lines in the corners (RESET PIN, the highlight buttons).
    Diagonals,
    /// A cross from corner to corner (remove target).
    Cross,
}

/// The state a face shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Look {
    #[default]
    Plain,
    /// A glow inward from the frame.
    Highlight,
    /// The inside filled in a darker shade of the text colour.
    On,
}

/// Everything drawn around a face's text or picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Decor {
    pub frame: Frame,
    pub ornament: Ornament,
    pub look: Look,
}

/// Draws in pack units on an image of any size.
pub(crate) struct Painter<'a> {
    img: &'a mut RgbaImage,
    /// Image pixels per pack unit.
    k: f32,
    color: Color,
}

impl<'a> Painter<'a> {
    pub(crate) fn new(img: &'a mut RgbaImage, color: Color) -> Self {
        let k = img.width() as f32 / PACK;
        Self { img, k, color }
    }

    /// Draw the background parts: the on fill or the glow.
    pub(crate) fn look(&mut self, decor: &Decor) {
        let (x0, y0, x1, y1) = frame_rect(decor.frame);
        let inner = FRAME_HALF;
        match decor.look {
            Look::Plain => {}
            Look::On => {
                let c = self.color;
                let shade = Color::rgba(
                    (f32::from(c.r) * ON_SHADE) as u8,
                    (f32::from(c.g) * ON_SHADE) as u8,
                    (f32::from(c.b) * ON_SHADE) as u8,
                    255,
                );
                self.paint(shade, |p, px| {
                    // Up to the middle of the stroke, so no gap shows under it.
                    coverage(rrect(p, x0, y0, x1, y1, FRAME_RADIUS), px)
                });
            }
            Look::Highlight => {
                let color = self.color;
                self.paint(color, |p, _| {
                    let inside = -rrect(p, x0, y0, x1, y1, FRAME_RADIUS) - inner;
                    if inside < 0.0 {
                        return 0.0;
                    }
                    (GLOW_ALPHA / 255.0) * (1.0 - inside / GLOW_REACH).max(0.0)
                });
            }
        }
    }

    /// Draw the frame and the ornament.
    pub(crate) fn lines(&mut self, decor: &Decor) {
        let color = self.color;
        if decor.frame != Frame::None {
            let (x0, y0, x1, y1) = frame_rect(decor.frame);
            self.paint(color, |p, px| {
                stroke(rrect(p, x0, y0, x1, y1, FRAME_RADIUS), FRAME_HALF, px)
            });
        }
        match decor.ornament {
            Ornament::None => {}
            Ornament::Brackets => self.brackets(49.0, 52.0, 5.0, false),
            Ornament::BracketsWide => self.brackets(24.0, 52.0, 5.0, false),
            Ornament::BracketsIn => self.brackets(29.0, 52.0, 4.0, true),
            Ornament::Crosshair => {
                self.brackets(49.0, 52.0, 5.0, false);
                self.paint(color, |p, px| {
                    let mut d = f32::MAX;
                    for (a, b) in [(4.0, 72.0), (216.0, 284.0)] {
                        d = d.min(rect(p, 142.0, a, 146.0, b));
                        d = d.min(rect(p, a, 142.0, b, 146.0));
                    }
                    coverage(d, px)
                });
            }
            Ornament::Diagonals => {
                self.paint(color, |p, px| {
                    let mut d = f32::MAX;
                    for (a, b) in mirrored_segment((21.0, 21.0), (62.0, 62.0)) {
                        d = d.min(segment(p, a, b));
                    }
                    stroke(d, 1.75, px)
                });
            }
            Ornament::Cross => {
                self.paint(color, |p, px| {
                    let d = segment(p, (0.0, 0.0), (PACK, PACK)).min(segment(
                        p,
                        (PACK, 0.0),
                        (0.0, PACK),
                    ));
                    stroke(d, 2.3, px)
                });
            }
        }
    }

    /// A box around the area `(x0, y0, x1, y1)`, in image pixels: the outer
    /// edge of the stroke.
    pub(crate) fn word_box(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let k = self.k;
        let (x0, y0, x1, y1) = (x0 / k, y0 / k, x1 / k, y1 / k);
        let half = BOX_STROKE / 2.0;
        let color = self.color;
        self.paint(color, |p, px| {
            stroke(
                rect(p, x0 + half, y0 + half, x1 - half, y1 - half),
                half,
                px,
            )
        });
    }

    /// L-shaped corners `arm` long and `t` thick, the corner `inset` from
    /// the edge, or (`inward`) the corner at `inset + arm` and the arms
    /// reaching out to `inset`.
    fn brackets(&mut self, inset: f32, arm: f32, t: f32, inward: bool) {
        let color = self.color;
        self.paint(color, |p, px| {
            // Fold into the top-left quarter: the brackets are symmetric.
            let q = (p.0.min(PACK - p.0), p.1.min(PACK - p.1));
            let (a, b) = (inset, inset + arm);
            let d = if inward {
                rect(q, a, b - t, b, b).min(rect(q, b - t, a, b, b))
            } else {
                rect(q, a, a, b, a + t).min(rect(q, a, a, a + t, b))
            };
            coverage(d, px)
        });
    }

    /// Blend `color` over every pixel at the alpha `cover` gives for the
    /// pixel's centre, both in pack units: the point and one pixel's size.
    fn paint(&mut self, color: Color, cover: impl Fn((f32, f32), f32) -> f32) {
        let k = self.k;
        let px = 1.0 / k;
        let (w, h) = self.img.dimensions();
        for y in 0..h {
            for x in 0..w {
                let p = ((x as f32 + 0.5) * px, (y as f32 + 0.5) * px);
                let a = cover(p, px);
                if a > 0.0 {
                    blend(self.img.get_pixel_mut(x, y), color, a);
                }
            }
        }
    }
}

/// The frame's centre line `(x0, y0, x1, y1)`: an open side lies beyond the
/// edge, so its corners and its line are not on the face.
fn frame_rect(frame: Frame) -> (f32, f32, f32, f32) {
    let (a, b) = (FRAME_INSET, PACK - FRAME_INSET);
    let out = FRAME_RADIUS + 20.0;
    match frame {
        Frame::OpenLeft => (-out, a, b, b),
        Frame::OpenRight => (a, a, PACK + out, b),
        Frame::OpenTop => (a, -out, b, b),
        Frame::OpenBottom => (a, a, b, PACK + out),
        Frame::Sides => (a, -out, b, PACK + out),
        Frame::None | Frame::Full => (a, a, b, b),
    }
}

/// The four copies of the top-left segment `a`–`b`, one per corner.
fn mirrored_segment(a: (f32, f32), b: (f32, f32)) -> [((f32, f32), (f32, f32)); 4] {
    let m = |p: (f32, f32), fx: bool, fy: bool| {
        (
            if fx { PACK - p.0 } else { p.0 },
            if fy { PACK - p.1 } else { p.1 },
        )
    };
    [(false, false), (true, false), (false, true), (true, true)]
        .map(|(fx, fy)| (m(a, fx, fy), m(b, fx, fy)))
}

/// Signed distance from `p` to a rounded rectangle's edge, negative inside.
fn rrect(p: (f32, f32), x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
    let r = r.min(hw).min(hh);
    let qx = (p.0 - cx).abs() - hw + r;
    let qy = (p.1 - cy).abs() - hh + r;
    f32::hypot(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn rect(p: (f32, f32), x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    rrect(p, x0, y0, x1, y1, 0.0)
}

/// Distance from `p` to the segment `a`–`b`.
fn segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    f32::hypot(p.0 - a.0 - t * dx, p.1 - a.1 - t * dy)
}

/// How much of a pixel `px` wide lies inside a shape whose signed distance
/// is `d`, both in pack units.
fn coverage(d: f32, px: f32) -> f32 {
    (0.5 - d / px).clamp(0.0, 1.0)
}

/// Coverage of a line `half` thick on each side of where `d` is zero.
fn stroke(d: f32, half: f32, px: f32) -> f32 {
    coverage(d.abs() - half, px)
}

/// Source-over: `color` at `alpha` (0 to 1, times its own alpha) on `dst`.
pub(crate) fn blend(dst: &mut Rgba<u8>, color: Color, alpha: f32) {
    let sa = alpha.clamp(0.0, 1.0) * f32::from(color.a) / 255.0;
    if sa <= 0.0 {
        return;
    }
    let da = f32::from(dst.0[3]) / 255.0;
    let oa = sa + da * (1.0 - sa);
    let mix =
        |s: u8, d: u8| ((f32::from(s) * sa + f32::from(d) * da * (1.0 - sa)) / oa).round() as u8;
    dst.0 = [
        mix(color.r, dst.0[0]),
        mix(color.g, dst.0[1]),
        mix(color.b, dst.0[2]),
        (oa * 255.0).round() as u8,
    ];
}

/// `top` over `bottom`, both the same size.
pub(crate) fn overlay(bottom: &mut RgbaImage, top: &RgbaImage) {
    for (dst, src) in bottom.pixels_mut().zip(top.pixels()) {
        let c = Color::rgba(src.0[0], src.0[1], src.0[2], src.0[3]);
        blend(dst, c, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(decor: Decor) -> RgbaImage {
        let mut img = RgbaImage::new(288, 288);
        let mut p = Painter::new(&mut img, Color::WHITE);
        p.look(&decor);
        p.lines(&decor);
        img
    }

    fn alpha(img: &RgbaImage, x: u32, y: u32) -> u8 {
        img.get_pixel(x, y).0[3]
    }

    #[test]
    fn the_frame_sits_where_the_pack_draws_it() {
        let img = draw(Decor::default());
        // The pack: pixels 5 to 8 of row 144 full, 4 and 9 half.
        for x in 5..=8 {
            assert_eq!(alpha(&img, x, 144), 255, "x {x}");
        }
        assert!((100..=160).contains(&alpha(&img, 4, 144)));
        assert_eq!(alpha(&img, 12, 144), 0);
        assert_eq!(alpha(&img, 144, 144), 0, "nothing inside");
    }

    #[test]
    fn an_open_side_has_no_line_and_runs_to_the_edge() {
        let img = draw(Decor {
            frame: Frame::OpenRight,
            ..Decor::default()
        });
        assert_eq!(alpha(&img, 6, 144), 255, "left line");
        assert_eq!(alpha(&img, 281, 144), 0, "no right line");
        assert_eq!(alpha(&img, 287, 6), 255, "top line reaches the edge");
    }

    #[test]
    fn on_fills_the_inside_with_half_the_colour() {
        let img = draw(Decor {
            look: Look::On,
            ..Decor::default()
        });
        assert_eq!(img.get_pixel(144, 144).0, [127, 127, 127, 255]);
        assert_eq!(
            img.get_pixel(6, 144).0,
            [255, 255, 255, 255],
            "the frame stays white"
        );
        assert_eq!(alpha(&img, 1, 1), 0, "nothing outside the corner");
    }

    #[test]
    fn the_glow_fades_inward() {
        let img = draw(Decor {
            look: Look::Highlight,
            ..Decor::default()
        });
        let near = alpha(&img, 12, 144);
        let far = alpha(&img, 60, 144);
        assert!(near > 100 && far < 40 && far > 0, "{near} {far}");
        assert_eq!(alpha(&img, 144, 144), 0);
    }

    #[test]
    fn brackets_match_the_pack() {
        let img = draw(Decor {
            frame: Frame::None,
            ornament: Ornament::Brackets,
            ..Decor::default()
        });
        assert_eq!(alpha(&img, 50, 50), 255, "corner");
        assert_eq!(alpha(&img, 99, 51), 255, "arm end");
        assert_eq!(alpha(&img, 51, 99), 255);
        assert_eq!(alpha(&img, 237, 237), 255, "mirrored");
        assert_eq!(alpha(&img, 104, 51), 0);
        let inward = draw(Decor {
            frame: Frame::None,
            ornament: Ornament::BracketsIn,
            ..Decor::default()
        });
        assert_eq!(alpha(&inward, 79, 79), 255, "corner towards the centre");
        assert_eq!(alpha(&inward, 30, 78), 255);
        assert_eq!(alpha(&inward, 30, 30), 0);
    }

    #[test]
    fn decor_reads_from_kebab_case() {
        let d: Decor =
            serde_json::from_str(r#"{"frame":"open-left","ornament":"brackets-in","look":"on"}"#)
                .unwrap();
        assert_eq!(d.frame, Frame::OpenLeft);
        assert_eq!(d.ornament, Ornament::BracketsIn);
        assert_eq!(d.look, Look::On);
        assert_eq!(
            serde_json::from_str::<Decor>("{}").unwrap(),
            Decor::default()
        );
    }
}

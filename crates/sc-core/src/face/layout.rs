//! Where a label's text goes: the lines, the size they fit in, and the grid
//! of the pack's texts.
//!
//! The label modes judge a text with [`fit_text`] too, so an abbreviation is
//! made only where the drawn text would need it.

use streamdeck_render::{FontHandle, TextLine, WrapOptions, measure_line, wrap_text};

use super::FACE_SIZE;
use super::decor::{BOX_MIN_HALF, BOX_PAD, BOX_STROKE, PACK, PACK_ADVANCE, PACK_CAP, PACK_PITCH};
use super::style::KeyStyle;

/// Room left for glyph overshoot the measurement misses.
const WIDTH_MARGIN: f32 = 4.0;
/// The most height a text takes, in face pixels: inside the frame.
const MAX_HEIGHT: f32 = 128.0;
/// Beside a word boxed in the middle of a line, in pack units: less than half
/// the space to the next word, which may have a box too.
const INLINE_PAD: f32 = 13.0;

fn text_width(style: &KeyStyle) -> f32 {
    style.max_width - WIDTH_MARGIN
}

/// The largest size from `largest` down, in the style's steps, that `fits`;
/// the style's smallest size when none does.
fn shrink_to_fit(style: &KeyStyle, largest: f32, fits: impl Fn(f32) -> bool) -> f32 {
    // A user's style may have a step of 0, which would never end.
    let step = style.font_size_step.max(0.5);
    let mut size = largest;
    while !fits(size) && size > style.font_size_min {
        size = (size - step).max(style.font_size_min);
    }
    size
}

/// The largest size `text` can have in `style`: with many line breaks the
/// height limits it, and no abbreviation makes it larger.
pub(super) fn largest_size(text: &str, style: &KeyStyle) -> f32 {
    let breaks = text.matches('\n').count() as f32;
    let height = breaks * style.line_height + 1.0;
    let size = (MAX_HEIGHT / height).min(style.font_size_max);
    size.max(style.font_size_min)
}

/// The size `text` is drawn at in `style` and its lines. A text with line
/// breaks keeps exactly those lines, all at one size; any other is wrapped.
pub(super) fn fit_text(font: &FontHandle, text: &str, style: &KeyStyle) -> (f32, Vec<TextLine>) {
    let max_width = text_width(style);
    let lines_at = |size| {
        let wrap = |text, max_lines| {
            let opts = WrapOptions {
                max_width,
                max_lines,
            };
            wrap_text(font, size, text, &opts)
        };
        if !text.contains('\n') {
            return wrap(text, style.max_lines);
        }
        let blank = TextLine {
            text: String::new(),
            width_px: 0.0,
        };
        text.split('\n')
            .map(|line| wrap(line, 1).pop().unwrap_or_else(|| blank.clone()))
            .collect()
    };
    let size = shrink_to_fit(style, largest_size(text, style), |size| {
        lines_at(size).iter().all(|l| l.width_px <= max_width)
    });
    (size, lines_at(size))
}

/// First baseline and baseline spacing of `count` centred lines.
pub(super) fn multiline_layout(count: usize, size: f32, line_height: f32) -> (f32, f32) {
    let canvas = FACE_SIZE as f32;
    if count <= 1 {
        return (canvas / 2.0 + size * 0.35, 0.0);
    }
    let spacing = size * line_height;
    let block = spacing * (count - 1) as f32;
    ((canvas - block) / 2.0 + size * 0.35, spacing)
}

/// The pack's text grid at the size a face's text fits in, in face pixels.
pub(super) struct PackGrid {
    pub(super) size: f32,
    pub(super) cap: f32,
    pitch: f32,
    pub(super) pad: f32,
    /// One pack unit.
    unit: f32,
}

impl PackGrid {
    /// The pack's text size, or the style's largest if that is smaller, shrunk
    /// until the lines fit the height and each, with its box, the style's width.
    pub(super) fn fit(font: &FontHandle, lines: &[BoxedLine], style: &KeyStyle) -> Self {
        let k = FACE_SIZE as f32 / PACK;
        // Advance of one character per unit of size: the font is monospaced.
        let advance = measure_line(font, 100.0, "0") / 100.0;
        let pack_size = PACK_ADVANCE * k / advance;
        let grid_at = |size| Self::at(size, pack_size, k);
        let height = grid_at(pack_size).block(lines).height;
        let largest = (pack_size * (MAX_HEIGHT / height).min(1.0)).min(style.font_size_max);
        let size = shrink_to_fit(style, largest, |size| {
            let grid = grid_at(size);
            lines.iter().all(|l| {
                let text = measure_line(font, size, &l.text);
                let width = if l.boxes.is_empty() {
                    text
                } else {
                    2.0 * grid.box_half(l, text)
                };
                width <= text_width(style)
            })
        });
        grid_at(size)
    }

    fn at(size: f32, pack_size: f32, k: f32) -> Self {
        let s = k * size / pack_size;
        Self {
            size,
            cap: PACK_CAP * s,
            pitch: PACK_PITCH * s,
            pad: BOX_PAD * s,
            unit: s,
        }
    }

    /// Half the width of a box around a text `width` wide in `line`. One that
    /// is the whole line has the pack's room; within a line it stays clear of
    /// the words next to it.
    pub(super) fn box_half(&self, line: &BoxedLine, width: f32) -> f32 {
        if line.boxes == [(0, line.text.len())] {
            (width / 2.0 + self.pad).max(BOX_MIN_HALF * self.unit)
        } else {
            width / 2.0 + INLINE_PAD * self.unit
        }
    }

    /// Each line's baseline, the block centred with the boxes in it (a box on
    /// the first line moves the text down, as in the pack).
    pub(super) fn baselines(&self, lines: &[BoxedLine]) -> Vec<f32> {
        let block = self.block(lines);
        let first = (FACE_SIZE as f32 - block.height) / 2.0 + block.above;
        block.offsets.iter().map(|b| b + first).collect()
    }

    /// The pack's pitch, with a box's padding added to the gap between a boxed
    /// line and another; two boxed lines share the stroke between them.
    fn block(&self, lines: &[BoxedLine]) -> Block {
        let boxed = |l: Option<&BoxedLine>| l.is_some_and(|l| !l.boxes.is_empty());
        let mut last = 0.0;
        let mut offsets = vec![last];
        for pair in lines.windows(2) {
            last += match (boxed(pair.first()), boxed(pair.last())) {
                (true, true) => self.cap + 2.0 * self.pad - BOX_STROKE * self.unit,
                (false, false) => self.pitch,
                _ => self.pitch + self.pad,
            };
            offsets.push(last);
        }
        let above = self.cap + if boxed(lines.first()) { self.pad } else { 0.0 };
        let below = if boxed(lines.last()) { self.pad } else { 0.0 };
        Block {
            offsets,
            above,
            height: above + last + below,
        }
    }
}

/// The lines of a text as one block.
struct Block {
    /// The baselines, from the first one.
    offsets: Vec<f32>,
    /// From the top of the block to the first baseline.
    above: f32,
    height: f32,
}

/// A line with the square brackets taken out: `boxes` are the byte ranges of
/// `text` that were in brackets. An unclosed `[` stays text.
pub(super) struct BoxedLine {
    pub(super) text: String,
    pub(super) boxes: Vec<(usize, usize)>,
}

impl BoxedLine {
    /// The lines of one text. A box that goes on over a line's end becomes one
    /// on each line.
    pub(super) fn parse_all(lines: &[TextLine]) -> Vec<Self> {
        let mut lines: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
        for next in 1..lines.len() {
            let open = lines[next - 1].rfind('[') > lines[next - 1].rfind(']');
            let mut brackets = lines[next..].iter().flat_map(|l| l.matches(['[', ']']));
            if open && brackets.next() == Some("]") {
                lines[next - 1].push(']');
                lines[next].insert(0, '[');
            }
        }
        lines.iter().map(|l| Self::parse(l)).collect()
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::FaceKit;

    #[test]
    fn brackets_mark_boxed_words() {
        let line = BoxedLine::parse("SET [SLV] [MODE");
        assert_eq!(line.text, "SET SLV [MODE");
        assert_eq!(line.boxes, vec![(4, 7)]);
        assert_eq!(&line.text[4..7], "SLV");
    }

    #[test]
    fn a_box_goes_on_over_the_end_of_a_line() {
        let parse = |lines: &[&str]| -> Vec<(String, usize)> {
            let lines: Vec<TextLine> = lines
                .iter()
                .map(|l| TextLine {
                    text: l.to_string(),
                    width_px: 0.0,
                })
                .collect();
            BoxedLine::parse_all(&lines)
                .into_iter()
                .map(|l| (l.text, l.boxes.len()))
                .collect()
        };
        let line = |text: &str, boxes| (text.to_string(), boxes);
        assert_eq!(
            parse(&["LOCK [ALL", "DOORS", "NOW] OK"]),
            [line("LOCK ALL", 1), line("DOORS", 1), line("NOW OK", 1)]
        );
        // Never closed: it stays text.
        assert_eq!(
            parse(&["[ALL", "[DOORS]"]),
            [line("[ALL", 0), line("DOORS", 1)]
        );
    }

    #[test]
    fn line_breaks_decide_the_lines_and_the_size() {
        let kit = FaceKit::builtin();
        let (font, style) = (kit.font(""), kit.style("sck3"));
        let fit = |text| {
            let (size, lines) = fit_text(&font, text, style);
            let texts: Vec<String> = lines.into_iter().map(|l| l.text).collect();
            (size, texts)
        };
        let (wrapped, lines) = fit("ONE TWO THREE");
        assert_eq!(lines, ["ONE", "TWO", "THREE"]);
        // The same words on a line of their own need a smaller size.
        let (explicit, lines) = fit("ONE TWO THREE\n\nX");
        assert_eq!(lines, ["ONE TWO THREE", "", "X"]);
        assert!(explicit < wrapped, "{explicit} < {wrapped}");
        // Three lines leave the size alone, more get smaller to fit the height.
        assert_eq!(fit("A\nB\nC").0, style.font_size_max);
        assert!(fit("A\nB\nC\nD\nE").0 < style.font_size_max);
    }

    #[test]
    fn boxes_stay_apart_and_on_the_face() {
        let kit = FaceKit::builtin();
        let (font, style) = (kit.font(""), kit.style("sck3"));
        let grid_of = |text| {
            let lines = BoxedLine::parse_all(&fit_text(&font, text, style).1);
            (PackGrid::fit(&font, &lines, style), lines)
        };
        let (grid, lines) = grid_of("[A]\n[B]\n[C]\n[D]");
        let baselines = grid.baselines(&lines);
        assert!(baselines[0] - grid.cap - grid.pad >= 7.9, "{baselines:?}");
        assert!(baselines[3] + grid.pad <= 136.1, "{baselines:?}");
        // The next box starts on the stroke the last one ends with.
        let shared = baselines[0] + grid.pad - (baselines[1] - grid.cap - grid.pad);
        assert!((shared - BOX_STROKE * grid.unit).abs() < 0.01, "{shared}");

        // Two on one line, which the line break keeps from being wrapped.
        let (grid, lines) = grid_of("[A] [B]\nC");
        assert_eq!(lines[0].boxes, [(0, 1), (2, 3)]);
        let glyph = measure_line(&font, grid.size, "A");
        assert!(
            grid.box_half(&lines[0], glyph) < glyph,
            "less than half a space"
        );
    }
}

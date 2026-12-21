//! Label processing pipeline.
//!
//! A `LabelMode` is an ordered sequence of `LabelStep`s applied to a label
//! string before rendering.  Steps range from simple text transforms (uppercase,
//! lowercase, title-case) to render-aware abbreviation (`FitAbbreviate`) and
//! user-defined replacements / regex substitutions.  Every step keeps the
//! text's line breaks.
//!
//! Built-in presets (`none`, `uppercase`, `smart`, `compact`) are always
//! available.  Users can add custom modes by placing TOML files in
//! `<user dir>/labels/`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use streamdeck_render::FontHandle;

use super::abbreviations::AbbreviationTable;
use super::layout::{fit_text, largest_size};
use super::style::KeyStyle;
use super::words::{map_lines, map_words};

// ── Label Step ──────────────────────────────────────────────────────────────

/// A single transformation step in a label pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum LabelStep {
    // Simple transforms
    Uppercase,
    Lowercase,
    TitleCase,

    /// Always abbreviate all matched words using the global abbreviation table.
    Abbreviate,

    /// Only abbreviate when the text won't fit at a readable font size.
    /// Progressively applies abbreviations (highest-priority first) until the
    /// text fits or all candidates are exhausted.
    FitAbbreviate,

    // Data-carrying transforms
    /// User-defined word-level replacements (case-insensitive matching).
    Replace {
        words: HashMap<String, String>,
    },

    /// Regex find/replace, on each line of the label by itself.
    Regex {
        pattern: String,
        with: String,
    },
}

// ── Label Mode ──────────────────────────────────────────────────────────────

/// A named label processing pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabelMode {
    /// Unique identifier — set from filename stem when loaded from disk.
    #[serde(skip)]
    pub id: String,

    /// The name shown in the Label mode lists.
    #[serde(default)]
    pub name: String,

    /// Ordered list of transform steps.
    #[serde(default)]
    pub steps: Vec<LabelStep>,
}

// ── Label Context ───────────────────────────────────────────────────────────

/// Render-related parameters needed by `FitAbbreviate`.
///
/// Simple steps ignore these fields; only `FitAbbreviate` uses them to measure
/// text as it will be drawn.
pub struct LabelContext<'a> {
    pub abbrevs: &'a AbbreviationTable,
    pub font: &'a FontHandle,
    pub style: &'a KeyStyle,
}

// ── Pipeline Execution ──────────────────────────────────────────────────────

/// Apply a label mode's pipeline to the given text.
pub fn apply(mode: &LabelMode, text: &str, lctx: &LabelContext) -> String {
    let mut result = text.to_string();
    for step in &mode.steps {
        result = apply_step(step, &result, lctx);
    }
    result
}

fn apply_step(step: &LabelStep, text: &str, lctx: &LabelContext) -> String {
    match step {
        LabelStep::Uppercase => text.to_uppercase(),
        LabelStep::Lowercase => text.to_lowercase(),
        LabelStep::TitleCase => title_case(text),
        LabelStep::Abbreviate => lctx.abbrevs.apply(text),
        LabelStep::FitAbbreviate => fit_abbreviate(text, lctx),
        LabelStep::Replace { words } => apply_replacements(text, words),
        LabelStep::Regex { pattern, with } => apply_regex(text, pattern, with),
    }
}

// ── Title Case ──────────────────────────────────────────────────────────────

fn title_case(text: &str) -> String {
    map_words(text, |_, word| {
        let mut chars = word.chars();
        let first = chars.next()?.to_uppercase();
        Some(format!("{first}{}", chars.as_str().to_lowercase()))
    })
}

// ── Replace ─────────────────────────────────────────────────────────────────

/// Apply user-defined word-level replacements (case-insensitive matching).
fn apply_replacements(text: &str, words: &HashMap<String, String>) -> String {
    if words.is_empty() {
        return text.to_string();
    }

    // Build a lookup table keyed by uppercase
    let lookup: HashMap<String, &str> = words
        .iter()
        .map(|(k, v)| (k.to_uppercase(), v.as_str()))
        .collect();

    map_words(text, |_, word| {
        lookup.get(&word.to_uppercase()).map(|new| new.to_string())
    })
}

// ── Regex ───────────────────────────────────────────────────────────────────

fn apply_regex(text: &str, pattern: &str, replacement: &str) -> String {
    match regex::Regex::new(pattern) {
        Ok(re) => map_lines(text, |line| re.replace_all(line, replacement).into_owned()),
        Err(e) => {
            tracing::warn!("Invalid regex pattern '{pattern}': {e}");
            text.to_string()
        }
    }
}

// ── Fit Abbreviate ──────────────────────────────────────────────────────────

/// Abbreviate progressively until text fits at a readable font size.
fn fit_abbreviate(text: &str, lctx: &LabelContext) -> String {
    let style = lctx.style;
    let readable_threshold =
        ((style.font_size_max + style.font_size_min) / 2.0).min(largest_size(text, style));
    let readable = |text: &str| fit_text(lctx.font, text, style).0 >= readable_threshold;

    if readable(text) {
        return text.to_string();
    }

    // Sorted by priority desc, then savings desc: one more at a time.
    let candidates = lctx.abbrevs.candidates(text);
    let mut abbreviated = text.to_string();
    let mut applied: Vec<usize> = Vec::new();
    for i in 0..candidates.len() {
        applied.push(i);
        abbreviated = lctx.abbrevs.apply_candidates(text, &candidates, &applied);
        if readable(&abbreviated) {
            break;
        }
    }
    abbreviated
}

// ── Built-in Presets ────────────────────────────────────────────────────────

pub fn mode_none() -> LabelMode {
    LabelMode {
        id: "none".into(),
        name: "None".into(),
        steps: vec![],
    }
}

pub fn mode_uppercase() -> LabelMode {
    LabelMode {
        id: "uppercase".into(),
        name: "Uppercase".into(),
        steps: vec![LabelStep::Uppercase],
    }
}

pub fn mode_smart() -> LabelMode {
    LabelMode {
        id: "smart".into(),
        name: "Smart".into(),
        steps: vec![LabelStep::FitAbbreviate, LabelStep::Uppercase],
    }
}

pub fn mode_compact() -> LabelMode {
    LabelMode {
        id: "compact".into(),
        name: "Compact".into(),
        steps: vec![LabelStep::Abbreviate, LabelStep::Uppercase],
    }
}

/// All built-in label mode presets.
pub fn builtins() -> Vec<LabelMode> {
    vec![mode_none(), mode_uppercase(), mode_smart(), mode_compact()]
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_case_basic() {
        assert_eq!(title_case("hello world"), "Hello World");
        assert_eq!(title_case("TOGGLE POWER"), "Toggle Power");
        assert_eq!(title_case(""), "");
    }

    #[test]
    fn replace_case_insensitive() {
        let words: HashMap<String, String> = [
            ("quantum drive".into(), "QD".into()),
            ("retaliator".into(), "Reta".into()),
        ]
        .into();
        // Note: replace works word-by-word, so "quantum drive" as a two-word key
        // won't match word-by-word. Single-word replacements work.
        assert_eq!(apply_replacements("Retaliator", &words), "Reta");
        assert_eq!(apply_replacements("RETALIATOR", &words), "Reta");
    }

    #[test]
    fn every_step_keeps_line_breaks_and_boxes() {
        let kit = crate::face::FaceKit::builtin();
        let abbrevs = AbbreviationTable::builtin();
        let lctx = LabelContext {
            abbrevs: &abbrevs,
            font: &kit.font(""),
            style: kit.style("sck3"),
        };
        let step = |step, text| apply_step(&step, text, &lctx);
        let text = "remote turret\n[configuration]";
        assert_eq!(
            step(LabelStep::Uppercase, text),
            "REMOTE TURRET\n[CONFIGURATION]"
        );
        assert_eq!(step(LabelStep::Lowercase, text), text);
        assert_eq!(
            step(LabelStep::TitleCase, text),
            "Remote Turret\n[Configuration]"
        );
        assert_eq!(step(LabelStep::Abbreviate, text), "RMTE TURT\n[CFG]");
        assert_eq!(step(LabelStep::FitAbbreviate, text), "RMTE TURT\n[CFG]");
        let words = [("configuration".into(), "setup".into())].into();
        assert_eq!(
            step(LabelStep::Replace { words }, text),
            "remote turret\n[setup]"
        );
        let regex = LabelStep::Regex {
            pattern: r"\s+".into(),
            with: "-".into(),
        };
        assert_eq!(step(regex, text), "remote-turret\n[configuration]");
    }

    #[test]
    fn only_a_line_too_long_is_abbreviated() {
        let kit = crate::face::FaceKit::builtin();
        let abbrevs = AbbreviationTable::builtin();
        let lctx = LabelContext {
            abbrevs: &abbrevs,
            font: &kit.font(""),
            style: kit.style("sck3"),
        };
        // Wrapped, the words fit in three lines; on one line they do not.
        let wrapped = "Power Camera Target";
        assert_eq!(fit_abbreviate(wrapped, &lctx), wrapped);
        let explicit = "Power Camera Target\nOn";
        assert_ne!(fit_abbreviate(explicit, &lctx), explicit);
        // The height makes the last one small, which no abbreviation changes.
        for short in ["Power\nCamera\nTarget", "A\nB\nC\nD\nE\nF\nTarget"] {
            assert_eq!(fit_abbreviate(short, &lctx), short);
        }
    }

    #[test]
    fn regex_basic() {
        assert_eq!(
            apply_regex("v3.24.1 build", r"v\d+\.\d+\.\d+", ""),
            " build"
        );
    }

    #[test]
    fn regex_invalid_pattern_returns_original() {
        assert_eq!(apply_regex("test", r"[invalid", ""), "test");
    }
}

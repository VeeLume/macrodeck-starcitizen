//! Checks the texts the plugin shows. No separator strings facts together (a
//! dot, a bullet, a dash, a spaced pipe or slash): each fact gets a sentence
//! or its own place. Comments and tests are free. A text that needs one says
//! why in a comment with [`ALLOW`] on its line.

use std::path::{Path, PathBuf};

const ALLOW: &str = "ui-text: allow";
const REFUSED: &[&str] = &["·", "•", "—", "–", " | ", " / ", " - "];

/// What is wrong with a text, if anything.
fn fault(text: &str) -> Option<&'static str> {
    if let Some(found) = REFUSED.iter().find(|r| text.contains(**r)) {
        return Some(found);
    }
    // A broken line continuation leaves the source's indentation in the text.
    text.contains("\n   ").then_some("indentation")
}

/// The string literals of Rust source with their lines, without those in
/// comments and in the test module at the end.
fn literals(source: &str) -> Vec<(usize, String)> {
    let source = source.replace("\r\n", "\n");
    let code = source.split("\n#[cfg(test)]\nmod ").next().unwrap_or("");
    let chars: Vec<char> = code.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let (mut found, mut line, mut i) = (Vec::new(), 1, 0);
    while i < chars.len() {
        match at(i) {
            '\n' => line += 1,
            '/' if at(i + 1) == '/' => {
                while i < chars.len() && at(i) != '\n' {
                    i += 1;
                }
                continue;
            }
            // A character, not a lifetime.
            '\'' if at(i + 1) == '\\' => i += 2,
            '\'' if at(i + 2) == '\'' => i += 2,
            '"' => {
                let (start, mut text) = (line, String::new());
                i += 1;
                while i < chars.len() && at(i) != '"' {
                    if at(i) == '\\' {
                        i += 1;
                        match at(i) {
                            // A continued line: its break and indentation go.
                            '\n' => {
                                line += 1;
                                while at(i + 1).is_whitespace() {
                                    i += 1;
                                    line += usize::from(at(i) == '\n');
                                }
                            }
                            'n' => text.push('\n'),
                            c => text.push(c),
                        }
                    } else {
                        line += usize::from(at(i) == '\n');
                        text.push(at(i));
                    }
                    i += 1;
                }
                found.push((start, text));
            }
            _ => {}
        }
        i += 1;
    }
    found
}

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("ui_text.rs") {
            files.push(path);
        }
    }
}

#[test]
fn no_text_strings_facts_together() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("crates/sc-core/src"), &mut files);
    assert!(files.len() > 20, "the sources were not found");
    let mut faults = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = source.lines().collect();
        for (line, text) in literals(&source) {
            if let Some(what) = fault(&text)
                && !lines[line - 1].contains(ALLOW)
            {
                faults.push(format!("{}:{line}: {what:?} in {text:?}", file.display()));
            }
        }
    }
    for group in sc_core::toggles::groups() {
        for text in [&group.name, &group.label_on, &group.label_off] {
            if let Some(what) = fault(text) {
                faults.push(format!("toggle-groups.toml: {what:?} in {text:?}"));
            }
        }
    }
    let manifest = include_str!("../bundle/manifest.json");
    faults.extend(
        fault(manifest)
            .filter(|w| *w != "indentation")
            .map(|what| format!("bundle/manifest.json: {what:?}")),
    );
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}

#[test]
fn the_check_sees_what_it_should() {
    let source = "// a — comment\nlet c = '\"'; let l: &'static str = \"one\";\nf(\"two \\\n     lines\", \"a · b\");\n\n#[cfg(test)]\nmod tests { \"x — y\" }";
    let found = literals(source);
    let texts: Vec<&str> = found.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(texts, ["one", "two lines", "a · b"]);
    assert_eq!(found[2].0, 4);
    assert_eq!(fault("a · b"), Some("·"));
    assert_eq!(fault("one\\n                two"), None);
    assert_eq!(fault("one\n                two"), Some("indentation"));
    assert_eq!(fault("Eject [RAlt+Y] (Seats)"), None);
}

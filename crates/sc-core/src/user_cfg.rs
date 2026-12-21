//! The two lines of an installation's `user.cfg` that make the game serve its
//! telemetry since 5.0. The game reads the file at start and never writes it.
//!
//! Every other line, the order, the line endings and the encoding stay.

use std::io;
use std::path::Path;

use crate::Installation;

/// The settings, each with the value the game was seen to serve with.
pub const TELEMETRY: [(&str, &str); 2] = [
    ("grpc.client.server.enabled", "true"),
    ("server.game.telemetry.enabled", "1"),
];

/// Whether the file turns the telemetry on. A file that is not there does not.
pub fn telemetry_on(install: &Installation) -> io::Result<bool> {
    let content = read(&install.user_cfg())?;
    Ok(TELEMETRY
        .iter()
        .all(|(key, value)| is_set(&content, key, value)))
}

/// Set both lines, creating the file if there is none.
pub fn turn_on_telemetry(install: &Installation) -> io::Result<()> {
    let path = install.user_cfg();
    let before = read(&path)?;
    let after = with_telemetry(&before);
    if after == before {
        return Ok(());
    }
    // In one step, so the game never reads half a file.
    let new = path.with_extension("cfg.new");
    std::fs::write(&new, after)?;
    std::fs::rename(&new, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// Bytes, since the file may hold comments in any encoding.
fn read(path: &Path) -> io::Result<Vec<u8>> {
    match std::fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        other => other,
    }
}

fn with_telemetry(content: &[u8]) -> Vec<u8> {
    let eol: &[u8] = if content.contains(&b'\n') && !content.windows(2).any(|w| w == b"\r\n") {
        b"\n"
    } else {
        b"\r\n"
    };
    let mut lines: Vec<Vec<u8>> = content
        .split_inclusive(|b| *b == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    for (key, value) in TELEMETRY {
        if is_set(&lines.concat(), key, value) {
            continue;
        }
        let setting = format!("{key} = {value}").into_bytes();
        // The last assignment is the one in effect.
        if let Some(line) = lines.iter_mut().rfind(|l| value_of(l, key).is_some()) {
            let bom = line.starts_with(BOM);
            let end = line.len() - line.trim_ascii_end().len();
            let end = line.split_off(line.len() - end);
            *line = [if bom { BOM } else { b"" }, &setting, &end].concat();
            continue;
        }
        if let Some(last) = lines.last_mut()
            && !last.ends_with(b"\n")
        {
            last.extend_from_slice(eol);
        }
        lines.push([&setting, eol].concat());
    }
    lines.concat()
}

const BOM: &[u8] = b"\xef\xbb\xbf";

fn is_set(content: &[u8], key: &str, value: &str) -> bool {
    content
        .split(|b| *b == b'\n')
        .filter_map(|line| value_of(line, key))
        .next_back()
        .is_some_and(|v| v.eq_ignore_ascii_case(value.as_bytes()))
}

/// What `line` sets `key` to, if it does: not a comment, not a longer key.
fn value_of<'a>(line: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let line = line.strip_prefix(BOM).unwrap_or(line);
    let rest = line.trim_ascii().strip_prefix(key.as_bytes())?;
    let value = rest.trim_ascii_start().strip_prefix(b"=")?;
    Some(value.trim_ascii())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRPC: &str = "grpc.client.server.enabled = true";
    const GAME: &str = "server.game.telemetry.enabled = 1";

    fn turned_on(before: &str) -> String {
        let after = with_telemetry(before.as_bytes());
        for (key, value) in TELEMETRY {
            assert!(is_set(&after, key, value), "{key}");
        }
        assert_eq!(with_telemetry(&after), after, "twice is once");
        String::from_utf8(after).unwrap()
    }

    #[test]
    fn a_new_file_gets_both_lines() {
        assert_eq!(turned_on(""), format!("{GRPC}\r\n{GAME}\r\n"));
    }

    #[test]
    fn everything_else_stays() {
        assert_eq!(
            turned_on("; mine\r\ng_language = english"),
            format!("; mine\r\ng_language = english\r\n{GRPC}\r\n{GAME}\r\n")
        );
        assert_eq!(turned_on("a = 1\n"), format!("a = 1\n{GRPC}\n{GAME}\n"));
        let latin = b"; f\xfcr mich\r\n";
        assert!(with_telemetry(latin).starts_with(latin));
    }

    #[test]
    fn a_line_that_is_on_stays_as_it_is() {
        let mine = "server.game.telemetry.enabled=1\r\n  grpc.client.server.enabled =TRUE\r\n";
        assert_eq!(turned_on(mine), mine);
    }

    #[test]
    fn a_line_that_is_off_is_changed_in_place() {
        assert_eq!(
            turned_on("server.game.telemetry.enabled = 0\r\nsys_maxfps = 60\r\n"),
            format!("{GAME}\r\nsys_maxfps = 60\r\n{GRPC}\r\n")
        );
        assert_eq!(
            turned_on("\u{feff}grpc.client.server.enabled = false\n"),
            format!("\u{feff}{GRPC}\n{GAME}\n")
        );
        // The last one counts.
        assert_eq!(
            turned_on(&format!("{GAME}\nserver.game.telemetry.enabled = 0\n")),
            format!("{GAME}\n{GAME}\n{GRPC}\n")
        );
    }

    #[test]
    fn comments_and_longer_keys_do_not_count() {
        for line in [
            "; server.game.telemetry.enabled = 1",
            "-- server.game.telemetry.enabled = 1",
            "server.game.telemetry.enabled.x = 1",
            "server.game.telemetry.enabled = 10",
        ] {
            assert!(!is_set(line.as_bytes(), TELEMETRY[1].0, "1"), "{line}");
        }
    }
}

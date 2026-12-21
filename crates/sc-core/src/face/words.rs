//! Changing a label word by word, without losing how the user laid it out:
//! line breaks stay, and a word in a box (`[WORD]`) stays in it.

/// The words of `text`, without the brackets of a box.
pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().map(|word| split_brackets(word).1)
}

/// `text` with each word replaced by what `change` makes of it; `None` keeps
/// it. `change` gets the words as [`words`] lists them, with their index.
pub(super) fn map_words(
    text: &str,
    mut change: impl FnMut(usize, &str) -> Option<String>,
) -> String {
    let mut index = 0;
    let mut map_word = |word: &str| {
        let (open, inner, close) = split_brackets(word);
        let changed = change(index, inner);
        index += 1;
        match changed {
            Some(new) => format!("{open}{new}{close}"),
            None => word.to_string(),
        }
    };
    map_lines(text, |line| {
        let words: Vec<String> = line.split_whitespace().map(&mut map_word).collect();
        words.join(" ")
    })
}

/// `text` with `change` applied to each line, so no change can take a line
/// break away.
pub(super) fn map_lines(text: &str, change: impl FnMut(&str) -> String) -> String {
    text.split('\n').map(change).collect::<Vec<_>>().join("\n")
}

/// A word and the brackets around it. A box may hold several words, so either
/// side can be alone.
fn split_brackets(word: &str) -> (&str, &str, &str) {
    let rest = word.trim_start_matches('[');
    let inner = rest.trim_end_matches(']');
    (
        &word[..word.len() - rest.len()],
        inner,
        &rest[inner.len()..],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_and_boxes_stay() {
        let text = "one  [two\nthree] \n\n[four] a[b]c";
        let listed: Vec<&str> = words(text).collect();
        assert_eq!(listed, ["one", "two", "three", "four", "a[b]c"]);
        let mut seen = Vec::new();
        let mapped = map_words(text, |i, word| {
            seen.push((i, word.to_string()));
            (word != "one").then(|| word.to_uppercase())
        });
        assert_eq!(mapped, "one [TWO\nTHREE]\n\n[FOUR] A[B]C");
        let indexed: Vec<_> = listed.iter().map(|w| w.to_string()).enumerate().collect();
        assert_eq!(seen, indexed);
    }

    #[test]
    fn lone_brackets_are_no_word() {
        assert_eq!(split_brackets("["), ("[", "", ""));
        assert_eq!(split_brackets("[]"), ("[", "", "]"));
        assert_eq!(split_brackets("SLV"), ("", "SLV", ""));
    }
}

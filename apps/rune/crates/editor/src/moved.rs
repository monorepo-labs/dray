//! Text dragged to another place in the box it is in (`moveText` in `lib/richDom.ts`).

use std::ops::Range;

/// `value` with the text in `from` moved to `to`, and the index it ends at.
/// `None` where `to` is inside it, which moves nothing. A tag of `tags` landing
/// against a word gets a space, or the two would read as one path or as no tag.
pub fn move_text(value: &str, from: Range<usize>, to: usize, tags: &[Range<usize>]) -> Option<(String, usize)> {
    if (from.start..=from.end).contains(&to) {
        return None;
    }
    let text = &value[from.clone()];
    let rest = [&value[..from.start], &value[from.end..]].concat();
    let at = if to < from.start { to } else { to - text.len() };
    let starts = |i| tags.iter().any(|tag| tag.start == i);
    let ends = |i| tags.iter().any(|tag| tag.end == i);
    let (before, after) = rest.split_at(at);
    // Whether two pieces would run into one word.
    let joins = |a: &str, b: &str| {
        let word = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
        word(a.chars().next_back()) && word(b.chars().next())
    };
    let gap = |on: bool| if on { " " } else { "" };
    let lead = gap((starts(from.start) || ends(to)) && joins(before, text));
    let tail = gap((ends(from.end) || starts(to)) && joins(text, after));
    let caret = at + lead.len() + text.len();
    Some(([before, lead, text, tail, after].concat(), caret))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALUE: &str = "read @src/lib/keep.ts first";
    const TAG: Range<usize> = 5..21;

    fn moved(value: &str, from: Range<usize>, to: usize) -> (String, usize) {
        move_text(value, from, to, &[TAG]).expect("it moves")
    }

    #[test]
    fn moves_a_tag_whole_either_way() {
        let spaced = "read @src/lib/keep.ts first ";
        assert_eq!(moved(spaced, TAG, 0), ("@src/lib/keep.ts read  first ".into(), 16));
        assert_eq!(moved(spaced, TAG, 28), ("read  first @src/lib/keep.ts".into(), 28));
    }

    #[test]
    fn keeps_a_tag_off_the_word_it_lands_against() {
        assert_eq!(moved(VALUE, TAG, 27), ("read  first @src/lib/keep.ts".into(), 28));
        assert_eq!(moved(VALUE, TAG, 2).0, "re @src/lib/keep.ts ad  first");
        assert_eq!(moved(VALUE, 0..4, 21).0, " @src/lib/keep.ts read first");
        assert_eq!(moved(VALUE, 22..27, 5).0, "read first @src/lib/keep.ts ");
    }

    #[test]
    fn moves_plain_words_as_they_are_and_nothing_dropped_on_itself() {
        assert_eq!(move_text("ab cd", 0..2, 5, &[]).unwrap().0, " cdab");
        assert_eq!(move_text(VALUE, TAG, 8, &[]), None);
        assert_eq!(move_text(VALUE, TAG, 21, &[]), None);
    }
}

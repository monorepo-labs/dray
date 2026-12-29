//! `lib/list.ts`: carrying a markdown list marker onto the next line.

/// A list item, up to the caret: indent, marker, the gap after it, what was typed.
struct Marked<'a> {
    indent: &'a str,
    marker: &'a str,
    gap: &'a str,
    body: &'a str,
}

fn blanks(s: &str) -> usize {
    s.len() - s.trim_start_matches([' ', '\t']).len()
}

fn item(line: &str) -> Option<Marked<'_>> {
    let (indent, rest) = line.split_at(blanks(line));
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let len = match rest.as_bytes().get(digits)? {
        b'.' | b')' if digits > 0 => digits + 1,
        b'-' | b'*' | b'+' if digits == 0 => 1,
        _ => return None,
    };
    let (marker, rest) = rest.split_at(len);
    let (gap, body) = rest.split_at(blanks(rest));
    (!gap.is_empty() && !body.contains(['\r', '\u{2028}', '\u{2029}'])).then_some(Marked {
        indent,
        marker,
        gap,
        body,
    })
}

impl Marked<'_> {
    /// The number and what closes it, `.` or `)`.
    fn number(&self) -> Option<(u64, &str)> {
        let (digits, close) = self.marker.split_at(self.marker.len() - 1);
        digits.parse().ok().map(|n| (n, close))
    }
}

/// The lines from `from` on, renumbered from `next` while they stay in the same
/// list. A deeper item is a nested list and is stepped over untouched; anything
/// else ends the walk.
fn renumber(text: &str, from: usize, indent: &str, mut next: u64) -> String {
    let mut walking = true;
    let lines: Vec<String> = text[from..]
        .split('\n')
        .map(|line| {
            let found = if walking { item(line) } else { None };
            let Some(at) = found else {
                walking = false;
                return line.to_owned();
            };
            if at.indent.len() > indent.len() {
                return line.to_owned();
            }
            let Some((_, close)) = at.number().filter(|_| at.indent == indent) else {
                walking = false;
                return line.to_owned();
            };
            let line = format!("{indent}{next}{close}{}{}", at.gap, at.body);
            next = next.saturating_add(1);
            line
        })
        .collect();
    text[..from].to_owned() + &lines.join("\n")
}

/// Where the line after `at` begins, or the text's end when there is none.
fn next_line(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |cut| at + cut + 1)
}

/// What Return makes of `text` with the caret at byte `caret`: the new text and
/// caret, or `None` outside a list, where a bare newline is right.
///
/// An item with nothing typed in it is the reader leaving the list, so its
/// marker is taken back off and no line is added.
pub fn continue_list(text: &str, caret: usize) -> Option<(String, usize)> {
    let before = text.get(..caret)?;
    let start = before.rfind('\n').map_or(0, |cut| cut + 1);
    let at = item(&before[start..])?;
    let number = at.number();

    // Only where the rest of the line is empty too: a caret parked at `- |item`
    // is someone editing, not someone finishing.
    let rest = &text[caret..];
    if at.body.is_empty() && (rest.is_empty() || rest.starts_with('\n')) {
        let mut out = text[..start].to_owned() + rest;
        if let Some((n, _)) = number {
            out = renumber(&out, next_line(&out, start), at.indent, n);
        }
        return Some((out, start));
    }

    let next = match number {
        Some((n, close)) => format!("{}{close}", n.saturating_add(1)),
        None => at.marker.to_owned(),
    };
    let insert = format!("\n{}{next}{}", at.indent, at.gap);
    let caret = caret + insert.len();
    let mut out = format!("{before}{insert}{rest}");
    if let Some((n, _)) = number {
        out = renumber(&out, next_line(&out, caret), at.indent, n.saturating_add(2));
    }
    Some((out, caret))
}

/// `lib/list.test.ts`, case for case. `|` marks the caret.
#[cfg(test)]
mod tests {
    use super::continue_list;

    fn at(marked: &str) -> Option<(String, usize)> {
        let caret = marked.find('|').expect("a caret");
        continue_list(&marked.replacen('|', "", 1), caret)
    }

    #[track_caller]
    fn becomes(from: &str, to: &str) {
        let (text, caret) = at(from).expect("a list");
        assert_eq!(format!("{}|{}", &text[..caret], &text[caret..]), to);
    }

    #[test]
    fn carries_a_bullet_onto_the_next_line() {
        becomes("- one|", "- one\n- |");
    }

    #[test]
    fn keeps_the_marker_and_indent_the_reader_chose() {
        becomes("  * one|", "  * one\n  * |");
    }

    #[test]
    fn increments_an_ordered_item_keeping_its_delimiter() {
        becomes("1. one|", "1. one\n2. |");
        becomes("9) one|", "9) one\n10) |");
    }

    #[test]
    fn splits_an_item_at_the_caret_and_leaves_the_rest_under_the_new_marker() {
        becomes("- one| two", "- one\n- | two");
    }

    #[test]
    fn reads_the_carets_line_not_the_first() {
        becomes("intro\n- one|", "intro\n- one\n- |");
    }

    #[test]
    fn takes_the_marker_back_off_an_empty_item_instead_of_adding_a_line() {
        becomes("- one\n- |", "- one\n|");
    }

    #[test]
    fn keeps_the_marker_where_the_empty_item_has_text_after_the_caret() {
        becomes("- one\n- |two", "- one\n- \n- |two");
    }

    #[test]
    fn does_nothing_outside_a_list() {
        assert_eq!(at("plain|"), None);
        assert_eq!(at("-no gap|"), None);
        assert_eq!(at("a - b|"), None);
    }

    #[test]
    fn a_number_as_big_as_they_come_stays_put() {
        let top = u64::MAX;
        becomes(
            &format!("{top}. a|\n{top}. b"),
            &format!("{top}. a\n{top}. |\n{top}. b"),
        );
    }

    #[test]
    fn renumbers_the_items_below_an_insertion() {
        becomes("1. a|\n2. b\n3. c", "1. a\n2. |\n3. b\n4. c");
    }

    #[test]
    fn renumbers_the_items_below_a_removal() {
        becomes("1. a\n2. |\n3. b", "1. a\n|\n2. b");
    }

    #[test]
    fn steps_over_a_nested_list_and_stops_at_prose() {
        becomes(
            "1. a|\n  1. x\n2. b\ndone\n3. c",
            "1. a\n2. |\n  1. x\n3. b\ndone\n3. c",
        );
    }

    #[test]
    fn steps_over_a_nested_bullet_under_a_numbered_parent() {
        becomes("1. a|\n  - child\n2. b", "1. a\n2. |\n  - child\n3. b");
    }

    #[test]
    fn leaves_bullets_below_alone() {
        becomes("- a|\n- b", "- a\n- |\n- b");
    }
}

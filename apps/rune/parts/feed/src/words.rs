//! A message cut to what a post shows of it.

use ui_text::borrowed::media_kind;

/// The lines of a post, and about how many letters one holds at its width.
const LINES: usize = 6;
const LINE: usize = 68;

/// A post's words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub text: String,
    /// There is more of it in its chat.
    pub cut: bool,
}

/// The first lines of `source`, as Markdown. A line that is nothing but a picture
/// or a recording goes, since a post shows those under its words.
pub fn cut(source: &str) -> Words {
    let lines: Vec<&str> = source.trim().lines().filter(|line| !only_media(line)).collect();
    let mut kept: Vec<String> = Vec::new();
    let mut room = LINES;
    let mut fenced = false;
    for line in lines {
        let fence = line.trim_start().starts_with("```");
        fenced ^= fence;
        if line.trim().is_empty() || fence {
            kept.push(line.to_string());
            continue;
        }
        let takes = if fenced { 1 } else { line.chars().count().div_ceil(LINE) };
        if takes <= room {
            room -= takes;
            kept.push(line.to_string());
            continue;
        }
        if room > 0 {
            kept.push(format!("{}…", start(line, room * LINE)));
        } else {
            ends_early(&mut kept, fenced);
        }
        return Words {
            text: tidy(&kept, fenced),
            cut: true,
        };
    }
    Words {
        text: tidy(&kept, false),
        cut: false,
    }
}

/// Marks the last line kept as not the last there is.
fn ends_early(kept: &mut Vec<String>, fenced: bool) {
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    match kept.last_mut() {
        Some(last) if !fenced && !last.trim_end().ends_with(['|', '`']) => {
            let there = last.trim_end().trim_end_matches(['.', ':', ',', ';']).len();
            last.truncate(there);
            last.push('…');
        }
        _ => kept.push("…".into()),
    }
}

fn tidy(kept: &[String], open: bool) -> String {
    let mut text = kept.join("\n").trim().to_string();
    if open {
        text.push_str("\n```");
    }
    text
}

/// The words of `line` that fit in `most` letters.
fn start(line: &str, most: usize) -> &str {
    let end = line.char_indices().nth(most).map_or(line.len(), |(at, _)| at);
    let whole = &line[..end];
    let word = whole.rfind(char::is_whitespace).filter(|at| *at > end / 2);
    whole[..word.unwrap_or(end)].trim_end_matches([' ', ',', ';', ':', '.'])
}

/// Whether `line` holds a picture's or a recording's place and nothing else.
fn only_media(line: &str) -> bool {
    let mut rest = line.trim().trim_start_matches(['-', '*', '•']).trim();
    let mut found = false;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("![") {
            let Some((_, after)) = after.split_once("](") else {
                return false;
            };
            let Some((_, after)) = after.split_once(')') else {
                return false;
            };
            (rest, found) = (after.trim_start(), true);
            continue;
        }
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let path = word.trim_matches(['`', '<', '>']);
        if !path.contains('/') || path.contains("](") || media_kind(path).is_none() {
            return false;
        }
        (rest, found) = (after.trim_start(), true);
    }
    found
}

/// Whether `words` already ask `question`, in much the same words. An agent
/// often files one a little shorter than it said it.
pub fn asks(words: &str, question: &str) -> bool {
    let split = |s: &str| -> Vec<String> {
        let words = s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
        words.map(str::to_lowercase).collect()
    };
    let there: std::collections::HashSet<String> = split(words).into_iter().collect();
    let asked = split(question);
    let shared = asked.iter().filter(|w| there.contains(*w)).count();
    shared * 10 >= asked.len() * 7
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_message_is_whole() {
        let said = "Done. The upload retries **three times**.\n\nTests pass.";
        assert_eq!(
            cut(said),
            Words {
                text: said.into(),
                cut: false
            }
        );
    }

    #[test]
    fn a_long_one_ends_after_a_few_lines_at_a_word() {
        let said = "word ".repeat(200);
        let words = cut(&said);
        assert!(words.cut && words.text.ends_with("word…"), "{}", words.text);
        assert!(words.text.chars().count() <= LINES * LINE + 1);

        let list: Vec<String> = (1..=9).map(|n| format!("- item {n}.")).collect();
        let words = cut(&list.join("\n"));
        assert!(words.cut && words.text.ends_with("- item 6…"), "{}", words.text);
    }

    #[test]
    fn code_cut_short_is_still_code() {
        let said = format!("Ran:\n\n```\n{}```\nDone.", "line\n".repeat(20));
        let words = cut(&said);
        assert!(words.cut && words.text.ends_with("line\n…\n```"), "{}", words.text);
    }

    #[test]
    fn what_it_shows_is_not_said_too() {
        let said = "Here it is.\n\n![after](/tmp/a.png)\n\n`/tmp/run.mp4`\n- /tmp/b.png /tmp/c.png\n\nSee /tmp/d.png for more.";
        let words = cut(said);
        assert!(!words.cut);
        for gone in ["a.png", "run.mp4", "b.png"] {
            assert!(!words.text.contains(gone), "{}", words.text);
        }
        assert!(words.text.contains("See /tmp/d.png for more."));
        assert_eq!(cut("![](/tmp/a.png)").text, "");
    }

    #[test]
    fn a_question_said_in_other_words_is_not_said_again() {
        let said = "Two ways to store it. Should I keep the 10k cap, or drop it?";
        assert!(asks(said, "Keep the 10k cap or drop it?"));
        assert!(!asks(said, "Which region does the bucket go in?"));
    }
}

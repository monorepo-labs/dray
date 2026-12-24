//! A tool call read out of the fragments still arriving (`lib/streaming.ts`).
//!
//! Its arguments only parse once whole, and on a `Write` that is after the whole
//! file. So the prefix is read as it stands, and only for the row's header. It is
//! scanned afresh each time: with nothing kept between frames, a fragment lost
//! can't spoil the rest.

use crate::tools::shorten_path;

/// A fragment may end inside an escape, which would not parse. Dropping that
/// tail costs a character.
fn decode(raw: &str) -> String {
    let slashes = raw.len() - raw.trim_end_matches('\\').len();
    let mut text = &raw[..raw.len() - slashes % 2];
    if let Some(at) = text.rfind("\\u") {
        let digits = &text[at + 2..];
        if digits.len() < 4 && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            text = &text[..at];
        }
    }
    // Half an emoji, whose other escape has yet to come.
    if let Some(at) = text.len().checked_sub(6)
        && let Some(half) = text.get(at..).and_then(|t| t.strip_prefix("\\u"))
        && matches!(u16::from_str_radix(half, 16), Ok(0xd800..=0xdbff))
    {
        text = &text[..at];
    }
    serde_json::from_str(&format!("\"{text}\"")).unwrap_or_else(|_| text.into())
}

/// The string under `key` in an object still arriving, and whether its closing
/// quote has.
fn read_string(json: &str, key: &str) -> Option<(String, bool)> {
    let quoted = format!("\"{key}\"");
    let rest = &json[json.find(&quoted)? + quoted.len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // Whatever it escapes, so an escaped quote can't end the value.
            b'\\' => i += 2,
            b'"' => return Some((decode(&rest[..i]), true)),
            _ => i += 1,
        }
    }
    Some((decode(rest), false))
}

/// What names a call, in the order its settled row prefers them, and whether it
/// is a path to shorten. Looked for on any tool: a path is a path wherever it is.
/// `description` stays behind `command`, which the settled row shows instead.
const TARGETS: [(&str, bool); 9] = [
    ("pattern", false),
    ("file_path", true),
    ("path", true),
    ("notebook_path", true),
    ("command", false),
    ("query", false),
    ("url", false),
    ("description", false),
    ("skill", false),
];

/// Where a whole file rides. By tool, since `content` means that nowhere else:
/// every todo has one.
fn content_key(name: &str) -> Option<&'static str> {
    match name {
        "Write" => Some("content"),
        "NotebookEdit" => Some("new_source"),
        _ => None,
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Arriving {
    /// `None` until the whole of it is here: a path growing by letters reads as a glitch.
    pub target: Option<String>,
    /// Lines of the file so far. `None` for a call that writes none.
    pub added: Option<usize>,
}

/// What can be shown of a call to `name` so far.
pub fn arriving(name: &str, json: &str) -> Arriving {
    let target = TARGETS.iter().find_map(|(key, is_path)| {
        let (value, _) = read_string(json, key).filter(|(_, whole)| *whole)?;
        Some(if *is_path { shorten_path(&value) } else { value })
    });
    let content = content_key(name).and_then(|key| read_string(json, key));
    let added = content.map(|(text, _)| {
        // A newline at the end has not started a line.
        let ended = text.is_empty() || text.ends_with('\n');
        text.matches('\n').count() + usize::from(!ended)
    });
    Arriving { target, added }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn read(name: &str, json: &str) -> (Option<String>, Option<usize>) {
        let Arriving { target, added } = arriving(name, json);
        (target, added)
    }

    fn target(name: &str, json: &str) -> Option<String> {
        arriving(name, json).target
    }

    fn added(name: &str, json: &str) -> Option<usize> {
        arriving(name, json).added
    }

    #[test]
    fn counts_the_lines_of_a_writes_content_as_they_arrive() {
        let json = r#"{"file_path":"/a/b/c.py","content":"one\ntwo\nthree""#;
        assert_eq!(read("Write", json), (Some("b/c.py".into()), Some(3)));
    }

    #[test]
    fn does_not_open_a_line_a_trailing_newline_hasnt_started() {
        assert_eq!(
            added("Write", r#"{"file_path":"/a/c.py","content":"one\ntwo\n""#),
            Some(2)
        );
    }

    #[test]
    fn reports_zero_for_content_that_has_only_just_opened() {
        assert_eq!(added("Write", r#"{"file_path":"/a/c.py","content":""#), Some(0));
    }

    #[test]
    fn survives_a_fragment_that_ends_mid_escape() {
        assert_eq!(added("Write", r#"{"file_path":"/a/c.py","content":"tail\"#), Some(1));
        assert_eq!(decode(r"caf\u00e"), "caf");
        assert_eq!(decode(r"caf\u00e9"), "café");
        assert_eq!(decode(r"a\\"), r"a\");
        for cut in [r"a\nb\ud83d", r"a\nb\ud83d\", r"a\nb\ud83d\ude0"] {
            assert_eq!(decode(cut), "a\nb");
        }
        assert_eq!(decode(r"b\ud83d\ude00"), "b😀");
    }

    #[test]
    fn does_not_let_an_escaped_quote_end_the_value_early() {
        let json = r#"{"file_path":"/a/c.py","content":"say \"hi\" now\nnext"#;
        assert_eq!(added("Write", json), Some(2));
    }

    #[test]
    fn counts_notebook_edits_new_source() {
        let json = r#"{"notebook_path":"/a/n.ipynb","new_source":"x = 1\ny = 2""#;
        assert_eq!(added("NotebookEdit", json), Some(2));
    }

    #[test]
    fn ignores_a_content_key_nested_inside_todo_writes_todos() {
        let json = r#"{"todos":[{"content":"Fix the bug","status":"pending""#;
        assert_eq!(read("TodoWrite", json), (None, None));
    }

    #[test]
    fn ignores_a_content_param_on_an_unenumerated_mcp_tool() {
        assert_eq!(added("mcp__notes__save", r#"{"content":"one\ntwo","title":"t"}"#), None);
    }

    #[test]
    fn gives_an_edit_its_path_but_no_line_count() {
        let json = r#"{"file_path":"/a/b/c.py","old_string":"a","new_string":"b\nc"}"#;
        assert_eq!(read("Edit", json), (Some("b/c.py".into()), None));
    }

    #[test]
    fn keeps_a_command_whole_rather_than_shortening_it_as_a_path() {
        let json = r#"{"command":"find /a/b -name x"}"#;
        assert_eq!(target("Bash", json).unwrap(), "find /a/b -name x");
    }

    #[test]
    fn names_a_search_by_its_pattern_not_the_directory_it_looks_in() {
        for json in [
            r#"{"pattern":"fn main","path":"/a/b/src"}"#,
            r#"{"path":"/a/b/src","pattern":"fn main"}"#,
        ] {
            assert_eq!(target("Grep", json).unwrap(), "fn main");
        }
    }

    #[test]
    fn prefers_the_command_over_the_description_when_both_have_landed() {
        let json = r#"{"command":"ls -la","description":"list the files"}"#;
        assert_eq!(target("Bash", json).unwrap(), "ls -la");
    }

    #[test]
    fn withholds_a_target_until_its_closing_quote_arrives() {
        assert_eq!(target("Write", r#"{"file_path":"/a/b/part"#), None);
    }

    #[test]
    fn names_a_skill_once_its_name_has_landed_not_while_its_brief_streams() {
        let brief = r#"{"args":"screenshot localhost:1420"#;
        assert_eq!(target("Skill", brief), None);
        let json = format!(r#"{brief}","skill":"agent-browser""#);
        assert_eq!(target("Skill", &json).unwrap(), "agent-browser");
    }

    #[test]
    fn reads_nothing_out_of_an_empty_prefix() {
        assert_eq!(read("Write", ""), (None, None));
    }

    const WRITE: &str = include_str!("../../../../desktop/src-tauri/src/harness/claude_code/fixtures/file_write.jsonl");

    /// The fragments of each tool block in the capture, in the order they came.
    fn blocks() -> Vec<(String, Vec<String>)> {
        let mut blocks: Vec<(String, Vec<String>)> = Vec::new();
        let mut open = false;
        for line in WRITE.lines().filter(|l| !l.is_empty()) {
            let line: Value = serde_json::from_str(line).unwrap();
            let event = &line["event"];
            match event["type"].as_str() {
                _ if line["type"] != "stream_event" => {}
                Some("content_block_start") => {
                    let block = &event["content_block"];
                    open = block["type"] == "tool_use";
                    if open {
                        blocks.push((block["name"].as_str().unwrap().into(), Vec::new()));
                    }
                }
                Some("content_block_delta") if open && event["delta"]["type"] == "input_json_delta" => {
                    let part = event["delta"]["partial_json"].as_str().unwrap();
                    blocks.last_mut().unwrap().1.push(part.into());
                }
                Some("content_block_stop") => open = false,
                _ => {}
            }
        }
        blocks
    }

    /// Every prefix a real `Write` passed through.
    fn prefixes() -> Vec<String> {
        let (_, parts) = blocks().into_iter().find(|(name, _)| name == "Write").unwrap();
        (1..=parts.len()).map(|n| parts[..n].concat()).collect()
    }

    #[test]
    fn names_a_real_write_and_its_path_long_before_the_call_commits() {
        let all = prefixes();
        assert!(all.len() > 50);
        let at = all.iter().position(|p| target("Write", p).is_some()).unwrap();
        assert!(at < all.len() / 10);
    }

    #[test]
    fn climbs_to_a_real_files_length() {
        let all = prefixes();
        let counts: Vec<usize> = all.iter().filter_map(|p| added("Write", p)).collect();
        assert!(counts.is_sorted());
        let whole: Value = serde_json::from_str(all.last().unwrap()).unwrap();
        let content = whole["content"].as_str().unwrap();
        assert!(content.ends_with('\n'));
        assert_eq!(*counts.last().unwrap(), content.lines().count());
    }

    #[test]
    fn resolves_every_captured_block_to_the_target_its_committed_row_shows() {
        for (tool, parts) in blocks() {
            let whole = parts.concat();
            let input: Value = serde_json::from_str(&whole).unwrap();
            let expected = input["file_path"].as_str().map(shorten_path);
            let expected = expected.or_else(|| input["command"].as_str().map(Into::into));
            assert_eq!(target(&tool, &whole), expected);
        }
    }

    /// The preview takes the first whole key it finds, so a `description` ahead
    /// of its command would show and then swap.
    #[test]
    fn puts_command_before_description_on_every_captured_bash_call() {
        let dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../desktop/src-tauri/src/harness/claude_code/fixtures"
        );
        let mut checked = 0;
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            let log = std::fs::read_to_string(path).unwrap();
            for line in log.lines().filter(|l| l.contains(r#""type":"assistant""#)) {
                // The raw text, since a parsed object forgets the order.
                for call in line.split(r#""name":"Bash","input":"#).skip(1) {
                    let Some(described) = call.find(r#""description":"#) else {
                        continue;
                    };
                    assert!(call.find(r#""command":"#).is_some_and(|at| at < described), "{call}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 0);
    }
}

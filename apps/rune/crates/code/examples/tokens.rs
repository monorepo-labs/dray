//! Prints what `rune-highlights` makes of files, for `scripts/colours.mjs`, or
//! with `--languages` every name it knows a language by, for `languages.mjs`.
//!
//! Reads `lang<TAB>path` lines, and writes one JSON line for each: the path and
//! its `[start, end, token]` runs, in UTF-16 units as JavaScript counts them.

use std::io::BufRead;

use rune_highlights::{Highlighter, Lang};

fn main() {
    if std::env::args().any(|arg| arg == "--languages") {
        let own = Lang::all().map(|lang| (lang.name(), lang));
        for (name, lang) in own.chain(Lang::aliases()) {
            println!("{name}\t{}", lang.name());
        }
        return;
    }
    let mut highlighter = Highlighter::new();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some((lang, path)) = line.split_once('\t') else {
            continue;
        };
        let Some(lang) = Lang::from_name(lang) else {
            eprintln!("no language {lang}");
            continue;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let (mut byte, mut unit) = (0, 0);
        let mut units = |to: usize| {
            unit += text[byte..to].encode_utf16().count();
            byte = to;
            unit
        };
        let runs: Vec<_> = highlighter
            .highlight(lang, &text)
            .into_iter()
            .map(|(range, token)| serde_json::json!([units(range.start), units(range.end), token.name()]))
            .collect();
        println!(
            "{}",
            serde_json::json!({ "path": path, "lang": lang.name(), "runs": runs })
        );
    }
}

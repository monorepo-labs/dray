//! What drayhq.com/changelog.json answers, as far as this tab reads it, and the
//! three marks a line of it uses.
//!
//! The `updates` job reads the same feed for What's New. Parts can't share code,
//! so a crate for both is on this job's list of needs.

use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Hash, Deserialize)]
#[serde(default)]
pub struct Release {
    pub version: String,
    pub date: Option<String>,
    pub beta: bool,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Hash, Deserialize)]
pub struct Section {
    pub kind: Kind,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    New,
    Improved,
    Fixed,
}

#[derive(Clone, Debug, Default, PartialEq, Hash, Deserialize)]
#[serde(default)]
pub struct Item {
    pub title: Option<String>,
    pub body: String,
    pub media: Vec<Media>,
}

#[derive(Clone, Debug, Default, PartialEq, Hash, Deserialize)]
#[serde(default)]
pub struct Media {
    pub kind: String,
    pub url: String,
    pub alt: String,
}

/// Betas belong to the beta channel alone.
pub fn for_channel(releases: &[Release], beta: bool) -> impl Iterator<Item = &Release> {
    releases.iter().filter(move |r| beta || !r.beta)
}

/// "Dec 23, 2026" for the feed's `2026-12-23`.
pub fn date(date: &str) -> String {
    match chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(day) => day.format("%b %-d, %Y").to_string(),
        Err(_) => "Invalid Date".into(),
    }
}

/// A run of a changelog line.
#[derive(Clone, Debug, PartialEq)]
pub enum Run<'a> {
    Text(&'a str),
    Code(&'a str),
    Bold(&'a str),
    Link { words: &'a str, url: &'a str },
}

/// Code, bold and links: the only marks a changelog line uses.
pub fn runs(line: &str) -> Vec<Run<'_>> {
    let mut runs = Vec::new();
    let (mut plain, mut at) = (0, 0);
    while at < line.len() {
        match mark(&line[at..]) {
            Some((run, len)) => {
                if plain < at {
                    runs.push(Run::Text(&line[plain..at]));
                }
                runs.push(run);
                at += len;
                plain = at;
            }
            None => at += line[at..].chars().next().map_or(1, char::len_utf8),
        }
    }
    if plain < line.len() {
        runs.push(Run::Text(&line[plain..]));
    }
    runs
}

/// The mark `s` opens with, and its length in bytes.
fn mark(s: &str) -> Option<(Run<'_>, usize)> {
    if let Some(rest) = s.strip_prefix("**") {
        let end = rest
            .find('*')
            .filter(|end| *end > 0 && rest[*end..].starts_with("**"))?;
        return Some((Run::Bold(&rest[..end]), end + 4));
    }
    if let Some(rest) = s.strip_prefix('`') {
        let end = rest.find('`').filter(|end| *end > 0)?;
        return Some((Run::Code(&rest[..end]), end + 2));
    }
    let rest = s.strip_prefix('[')?;
    let words = &rest[..rest.find(']').filter(|end| *end > 0)?];
    let url = rest[words.len() + 1..].strip_prefix('(')?;
    let url = &url[..url
        .find(|c: char| c == ')' || c.is_whitespace())
        .filter(|end| *end > 0)?];
    let len = words.len() + url.len() + 4;
    s[..len.min(s.len())]
        .ends_with(')')
        .then_some((Run::Link { words, url }, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            beta: version.contains('-'),
            ..Release::default()
        }
    }

    #[test]
    fn hides_betas_off_the_beta_channel() {
        let feed = [release("0.27.0-beta.1"), release("0.26.0")];
        let versions: Vec<_> = for_channel(&feed, false).map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["0.26.0"]);
        assert_eq!(for_channel(&feed, true).count(), 2);
    }

    #[test]
    fn splits_a_line_into_its_marks() {
        let line = "Run `dray` with **care**, see [the docs](https://x.y/z).";
        assert_eq!(
            runs(line),
            [
                Run::Text("Run "),
                Run::Code("dray"),
                Run::Text(" with "),
                Run::Bold("care"),
                Run::Text(", see "),
                Run::Link {
                    words: "the docs",
                    url: "https://x.y/z"
                },
                Run::Text("."),
            ]
        );
    }

    #[test]
    fn leaves_marks_that_never_close_as_text() {
        for line in [
            "a ` b",
            "** no",
            "[words] (url)",
            "[words](a b)",
            "[](x)",
            "``",
            "é*",
            "[a](b",
        ] {
            assert_eq!(runs(line), [Run::Text(line)], "{line}");
        }
    }

    #[test]
    fn dates_read_as_the_readers_do() {
        assert_eq!(date("2026-12-23"), "Dec 23, 2026");
        assert_eq!(date("2026-01-05"), "Jan 5, 2026");
    }

    #[test]
    fn reads_a_feed_with_fields_it_does_not_know() {
        let feed = r#"[{"version":"1.0.0","date":null,"notify":true,"beta":false,"sections":[
            {"kind":"fixed","items":[{"title":null,"body":"x","media":[],"highlight":{"apps":["ios"]}}]}]}]"#;
        let feed: Vec<Release> = serde_json::from_str(feed).unwrap();
        assert_eq!(feed[0].sections[0].kind, Kind::Fixed);
        assert_eq!(feed[0].sections[0].items[0].body, "x");
    }
}

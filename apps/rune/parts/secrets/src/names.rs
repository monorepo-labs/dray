//! `lib/secretPicker.ts`: searching the saved names, and which of them are
//! near the one asked for.

use std::collections::HashSet;

/// More saved secrets than this and the picker opens with a search field.
pub const SEARCH_AFTER: usize = 6;

/// The saved names a search keeps, in their order. Every word must appear in
/// the name, case aside, and `_` counts as a space.
pub fn matches<'a>(names: &[&'a str], query: &str) -> Vec<&'a str> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|w| !w.is_empty())
        .collect();
    let keeps = |name: &&&str| {
        let name = name.to_lowercase();
        words.iter().all(|w| name.contains(w))
    };
    names.iter().filter(keeps).copied().collect()
}

/// Words that say what kind of secret, never whose: two names sharing only
/// these are not the same secret.
const KIND_WORDS: [&str; 8] = ["TOKEN", "KEY", "API", "SECRET", "PAT", "PASSWORD", "ACCESS", "AUTH"];

fn words_of(name: &str) -> HashSet<String> {
    let same = |w: String| match w.as_str() {
        "GH" => "GITHUB".into(),
        "GL" => "GITLAB".into(),
        "CF" => "CLOUDFLARE".into(),
        "PASS" | "PW" | "PWD" => "PASSWORD".into(),
        _ => w,
    };
    name.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| same(w.to_uppercase()))
        .collect()
}

/// How near `saved` reads to `asked`: their shared words over all their words,
/// or 0 where they share none that says whose it is.
pub fn nearness(asked: &str, saved: &str) -> f32 {
    let (a, b) = (words_of(asked), words_of(saved));
    let shared: Vec<&String> = a.intersection(&b).collect();
    if shared.iter().all(|w| KIND_WORDS.contains(&w.as_str())) {
        return 0.0;
    }
    shared.len() as f32 / a.union(&b).count() as f32
}

/// The vault menu's rows split into Likely, nearest first, and the rest in the
/// order given. A tie keeps the order given, so the card's own machine stays
/// ahead of another.
pub fn split_likely<T>(asked: &str, rows: Vec<T>, name: impl Fn(&T) -> &str) -> (Vec<T>, Vec<T>) {
    let (mut likely, mut rest) = (Vec::new(), Vec::new());
    for row in rows {
        match nearness(asked, name(&row)) {
            0.0 => rest.push(row),
            score => likely.push((score, row)),
        }
    }
    likely.sort_by(|(x, a), (y, b)| y.total_cmp(x).then(name(a).len().cmp(&name(b).len())));
    (likely.into_iter().map(|(_, row)| row).collect(), rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 4] = ["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY", "GH_TOKEN"];

    #[test]
    fn keeps_everything_for_an_empty_search() {
        assert_eq!(matches(&NAMES, "  "), NAMES);
    }

    #[test]
    fn matches_part_of_a_name_case_aside() {
        assert_eq!(matches(&NAMES, "npm"), ["NPM_TOKEN"]);
        assert_eq!(matches(&NAMES, "Api"), ["OPENAI_API_KEY"]);
    }

    #[test]
    fn reads_underscores_and_spaces_alike_and_wants_every_word() {
        assert_eq!(matches(&NAMES, "github token"), ["GITHUB_TOKEN"]);
        assert_eq!(matches(&NAMES, "gh_tok"), ["GH_TOKEN"]);
        assert_eq!(matches(&NAMES, "token"), ["GITHUB_TOKEN", "NPM_TOKEN", "GH_TOKEN"]);
    }

    #[test]
    fn answers_nothing_when_nothing_matches() {
        assert!(matches(&NAMES, "stripe").is_empty());
    }

    #[test]
    fn puts_names_sharing_a_word_that_says_whose_first_nearest_first() {
        let saved = vec![
            "GITHUB_TOKEN",
            "NPM_TOKEN",
            "OPENAI_API_KEY",
            "RESEND_API_KEY",
            "VERCEL_AI_GATEWAY",
            "VERCEL_AI_GATEWAY_URL",
            "VERCEL_TOKEN",
        ];
        let (likely, rest) = split_likely("MIRROR_AI_GATEWAY_KEY", saved, |n| n);
        assert_eq!(likely, ["VERCEL_AI_GATEWAY", "VERCEL_AI_GATEWAY_URL"]);
        assert_eq!(
            rest,
            [
                "GITHUB_TOKEN",
                "NPM_TOKEN",
                "OPENAI_API_KEY",
                "RESEND_API_KEY",
                "VERCEL_TOKEN"
            ]
        );
    }

    #[test]
    fn never_counts_a_kind_word_alone() {
        assert_eq!(nearness("CARGO_TOKEN", "NPM_TOKEN"), 0.0);
        assert_eq!(nearness("GH_TOKEN", "GITHUB_TOKEN"), 1.0);
    }

    #[test]
    fn keeps_the_cards_own_machine_ahead_on_a_tie() {
        let mixed = vec![("VERCEL_AI_GATEWAY", "vps"), ("VERCEL_AI_GATEWAY", "local")];
        let (likely, _) = split_likely("AI_GATEWAY_KEY", mixed, |r| r.0);
        assert_eq!(likely.iter().map(|r| r.1).collect::<Vec<_>>(), ["vps", "local"]);
    }
}

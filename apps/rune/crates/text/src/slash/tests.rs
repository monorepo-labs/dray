//! `lib/slash.test.ts`, case for case.

use super::*;

fn command(name: &str, description: &str) -> SlashCommand {
    with_aliases(name, description, &[])
}

fn with_aliases(name: &str, description: &str, aliases: &[&str]) -> SlashCommand {
    SlashCommand {
        name: name.into(),
        description: description.into(),
        argument_hint: String::new(),
        aliases: aliases.iter().map(|a| a.to_string()).collect(),
    }
}

fn names<'a>(commands: impl IntoIterator<Item = &'a SlashCommand>) -> Vec<&'a str> {
    commands.into_iter().map(|c| c.name.as_str()).collect()
}

fn span(start: usize, end: usize, query: &str) -> Option<SlashSpan> {
    Some(SlashSpan {
        start,
        end,
        query: query.into(),
    })
}

fn query(text: &str, caret: usize) -> Option<String> {
    slash_span(text, caret).map(|s| s.query)
}

#[test]
fn opens_on_a_leading_slash_and_tracks_what_follows_it() {
    assert_eq!(query("/", 1).as_deref(), Some(""));
    assert_eq!(query("/rev", 4).as_deref(), Some("rev"));
    assert_eq!(slash_span("/rev", 4), span(0, 4, "rev"));
}

#[test]
fn opens_on_a_slash_after_a_space_between_two_words_or_at_the_end() {
    assert_eq!(slash_span("run /rev", 8), span(4, 8, "rev"));
    assert_eq!(slash_span("run /rev on this", 8), span(4, 8, "rev"));
    assert_eq!(query("run /", 5).as_deref(), Some(""));
}

#[test]
fn opens_on_a_slash_at_the_start_of_a_new_line() {
    assert_eq!(slash_span("first line\n/rev", 15), span(11, 15, "rev"));
}

#[test]
fn stays_shut_for_a_slash_inside_a_word() {
    for (text, caret) in [
        ("see https://drayhq.com/docs", 27),
        ("see https://drayhq.com/", 23),
        ("look at src/lib", 15),
        ("look at src/", 12),
        ("open ~/x/y", 10),
        ("about 1/2", 9),
        ("on 12/08", 8),
    ] {
        assert_eq!(query(text, caret), None, "{text}");
    }
}

#[test]
fn stays_shut_for_an_absolute_path() {
    assert_eq!(query("look at /usr/bin", 16), None);
    assert_eq!(query("/usr/bin", 8), None);
}

#[test]
fn closes_once_the_caret_moves_into_the_arguments() {
    assert_eq!(query("/review the diff", 16), None);
    assert_eq!(query("/review ", 8), None);
    assert_eq!(query("run /review ", 12), None);
}

#[test]
fn reopens_when_the_caret_goes_back_into_the_name() {
    assert_eq!(query("/review the diff", 7).as_deref(), Some("review"));
    assert_eq!(query("/review the diff", 4).as_deref(), Some("review"));
    assert_eq!(query("run /review the diff", 7).as_deref(), Some("review"));
}

#[test]
fn ignores_a_caret_sitting_before_the_slash() {
    assert_eq!(query("/rev", 0), None);
    assert_eq!(query("run /rev", 4), None);
}

/// Rust's own: offsets are bytes, and a caret past the end is nobody's.
#[test]
fn counts_bytes_past_a_wide_letter() {
    assert_eq!(slash_span("é /rev", 7), span(3, 7, "rev"));
    assert_eq!(slash_span("/rev", 9), None);
    assert_eq!(
        apply_command("é /rev", &span(3, 7, "rev").unwrap(), "review"),
        ("é /review ".into(), 11)
    );
}

fn mixed() -> Vec<SlashCommand> {
    vec![
        command("compact", "Free up context"),
        command("dataviz", "Chart guidance"),
        command("kiwi", "Prints a code (project)"),
        command("caveman", "Talk less (user)"),
        command("railway:deploy", "Deploy to Railway"),
    ]
}

#[test]
fn offers_claude_codes_installed_commands_and_none_of_its_own() {
    let commands = mixed();
    let offered = inline_commands(&commands, Some(Harness::ClaudeCode));
    assert_eq!(names(offered), ["kiwi", "caveman", "railway:deploy"]);
}

#[test]
fn offers_nothing_on_an_agent_that_only_expands_a_leading_command() {
    let commands = mixed();
    for harness in [Some(Harness::Pi), Some(Harness::Codex), None] {
        assert!(inline_commands(&commands, harness).is_empty());
    }
}

fn filterable() -> Vec<SlashCommand> {
    vec![
        command("compact", "Free up context"),
        with_aliases("clear", "Start a new session", &["reset", "new"]),
        command("railway:deploy", "Deploy to Railway"),
        command("usage", "Show plan limits"),
        command("cost", "Token usage for this session"),
        command("model", "Set the AI model for Claude Code"),
    ]
}

#[test]
fn filters_best_first() {
    let commands = filterable();
    let found = |q| names(filter_commands(&commands, q, false));
    // The given order when nothing is typed.
    assert_eq!(
        found(""),
        ["compact", "clear", "railway:deploy", "usage", "cost", "model"]
    );
    // A name prefix ahead of a description mention.
    assert_eq!(found("usage"), ["usage", "cost"]);
    // By its alias.
    assert_eq!(found("reset"), ["clear"]);
    // A namespaced command by its bare half.
    assert_eq!(found("deploy"), ["railway:deploy"]);
    // What matches nothing is dropped.
    assert!(found("zzz").is_empty());
    // In any case.
    assert_eq!(found("COMPACT"), ["compact"]);
}

#[test]
fn reads_the_two_signals_the_payload_actually_carries() {
    let source = |name, description| command_source(&command(name, description));
    assert_eq!(source("railway:deploy", "Deploy to Railway"), CommandSource::Plugin);
    assert_eq!(source("supalytics", "Query web analytics. (user)"), CommandSource::User);
    assert_eq!(
        source("review", "Pre-landing PR review. (gstack) (user)"),
        CommandSource::User
    );
    assert_eq!(
        source("compact", "Free up context by summarizing"),
        CommandSource::Harness
    );
    // A bundled skill is filed with the built-ins.
    assert_eq!(source("dataviz", "Use this skill whenever..."), CommandSource::Harness);
    // Ending in parentheses is not a scope.
    assert_eq!(
        source("clear", "Start a new session (resumable with /resume)"),
        CommandSource::Harness
    );
    assert_eq!(source("fast", "Toggle fast mode (Opus 5)"), CommandSource::Harness);
}

fn grouped(commands: &[SlashCommand], recent: &[&str]) -> Vec<(Option<&'static str>, Vec<String>)> {
    let all: Vec<_> = commands.iter().collect();
    let recent: Vec<_> = recent.iter().map(|n| n.to_string()).collect();
    group_commands(&all, &recent)
        .into_iter()
        .map(|g| (g.label, g.items.iter().map(|c| c.name.clone()).collect()))
        .collect()
}

fn browsable() -> Vec<SlashCommand> {
    vec![
        command("compact", "Free up context"),
        command("model", "Set the AI model"),
        command("railway:deploy", "Deploy to Railway"),
        command("supalytics", "Query analytics. (user)"),
    ]
}

fn group(label: Option<&'static str>, items: &[&str]) -> (Option<&'static str>, Vec<String>) {
    (label, items.iter().map(|n| n.to_string()).collect())
}

#[test]
fn orders_recents_then_harness_then_everything_installed() {
    assert_eq!(
        grouped(&browsable(), &["supalytics"]),
        [
            group(Some("Recently used"), &["supalytics"]),
            group(None, &["compact", "model"]),
            group(None, &["railway:deploy"]),
        ]
    );
}

#[test]
fn promotes_rather_than_duplicates() {
    let all: Vec<_> = grouped(&browsable(), &["compact"])
        .into_iter()
        .flat_map(|g| g.1)
        .collect();
    assert_eq!(all, ["compact", "model", "railway:deploy", "supalytics"]);
}

#[test]
fn ranks_recents_by_the_stored_order_newest_first() {
    assert_eq!(grouped(&browsable(), &["model", "compact"])[0].1, ["model", "compact"]);
}

#[test]
fn drops_remembered_names_that_no_longer_exist() {
    assert_eq!(grouped(&browsable(), &["long-gone", "compact"])[0].1, ["compact"]);
}

#[test]
fn caps_recents_so_they_cannot_fill_the_window() {
    let letters = ["a", "b", "c", "d", "e", "f"];
    let many: Vec<_> = letters.iter().map(|n| command(n, "")).collect();
    assert_eq!(grouped(&many, &letters)[0].1.len(), 4);
}

#[test]
fn drops_empty_groups_rather_than_drawing_an_empty_heading() {
    let one = [command("compact", "Free up context")];
    assert_eq!(grouped(&one, &[]), [group(None, &["compact"])]);
}

#[test]
fn prefix_only_keeps_name_prefixes_and_drops_the_rest() {
    let commands = [
        command("signin-flow", "Walk the login page"),
        command("railway:login", "Log in to Railway"),
        command("log", "Show the log"),
    ];
    let found = |q, prefix_only| names(filter_commands(&commands, q, prefix_only));
    assert_eq!(found("login", false), ["railway:login", "signin-flow"]);
    assert_eq!(found("login", true), ["railway:login"]);
    assert!(found("api", true).is_empty());
}

#[test]
fn finds_the_offered_commands_used_past_the_start_and_nothing_else() {
    let known = HashSet::from(["kiwi".to_string(), "caveman".to_string()]);
    assert_eq!(
        used_inline("check /kiwi then\n/caveman and /usr/bin", &known),
        ["kiwi", "caveman"]
    );
    assert!(used_inline("/kiwi at the start", &known).is_empty());
    assert!(used_inline("see https://x.com/kiwi", &known).is_empty());
}

fn apply(text: &str, caret: usize, name: &str) -> (String, usize) {
    apply_command(text, &slash_span(text, caret).unwrap(), name)
}

#[test]
fn completes_a_half_typed_name_and_leaves_the_caret_past_a_space() {
    assert_eq!(apply("/comp", 5, "compact"), ("/compact ".into(), 9));
}

#[test]
fn keeps_arguments_already_typed() {
    assert_eq!(apply("/rev the diff", 4, "review"), ("/review the diff".into(), 8));
}

#[test]
fn completes_a_bare_slash() {
    assert_eq!(apply("/", 1, "usage"), ("/usage ".into(), 7));
}

#[test]
fn lands_a_pick_mid_sentence_and_keeps_the_text_around_it() {
    assert_eq!(
        apply("check this with /ki then ship", 19, "kiwi"),
        ("check this with /kiwi then ship".into(), 22)
    );
    assert_eq!(
        apply("check this with /", 17, "kiwi"),
        ("check this with /kiwi ".into(), 22)
    );
    assert_eq!(apply("one\n/ki", 7, "kiwi"), ("one\n/kiwi ".into(), 10));
}

#[test]
fn splits_a_command_from_its_arguments() {
    assert_eq!(
        parse_slash_command("/compact keep the diff notes"),
        Some(("compact", "keep the diff notes"))
    );
    assert_eq!(parse_slash_command("/usage"), Some(("usage", "")));
    assert_eq!(parse_slash_command("/usage  "), Some(("usage", "")));
    assert_eq!(
        parse_slash_command("/railway:deploy now"),
        Some(("railway:deploy", "now"))
    );
    assert_eq!(
        parse_slash_command("/spec build\na login page"),
        Some(("spec", "build\na login page"))
    );
}

#[test]
fn leaves_prose_alone() {
    for text in ["check src/lib/slash.ts", "/", "// a comment", "/ spaced"] {
        assert_eq!(parse_slash_command(text), None, "{text}");
    }
}

//! `lib/handoff.test.ts`, case for case.

use std::collections::HashSet;

use super::*;

fn status() -> WorkStatus {
    WorkStatus {
        dirty: 0,
        branch: Some("feature".into()),
        default_branch: Some("main".into()),
        ahead_of_base: Some(2),
    }
}

fn dirty(dirty: u32) -> WorkStatus {
    WorkStatus { dirty, ..status() }
}

fn on(branch: &str) -> WorkStatus {
    WorkStatus {
        branch: Some(branch.into()),
        ..status()
    }
}

fn no_branch() -> WorkStatus {
    WorkStatus {
        branch: None,
        ..status()
    }
}

fn ids(status: Option<WorkStatus>, has_pr: bool, has_session: bool) -> Vec<String> {
    ids_of(status, has_pr, has_session, &defaults())
}

fn ids_of(status: Option<WorkStatus>, has_pr: bool, has_session: bool, config: &[Entry]) -> Vec<String> {
    let offers = offers(status.as_ref(), has_pr, has_session, config);
    offers.into_iter().map(|o| o.id).collect()
}

const NONE: [&str; 0] = [];

#[test]
fn offers_nothing_outside_a_repository() {
    assert_eq!(ids(Some(no_branch()), false, false), NONE);
    assert_eq!(ids(None, false, false), NONE);
}

#[test]
fn offers_nothing_on_a_settled_default_branch() {
    assert_eq!(ids(Some(on("main")), false, false), NONE);
}

#[test]
fn draws_the_local_action_before_the_remote_one() {
    assert_eq!(ids(Some(dirty(1)), false, false), ["commit", "pr"]);
}

#[test]
fn never_draws_more_than_three_buttons_as_shipped_nor_repeats_one() {
    let unknown = WorkStatus {
        ahead_of_base: None,
        ..dirty(9)
    };
    for status in [status(), dirty(1), unknown] {
        let drawn = ids(Some(status), false, true);
        assert!(drawn.len() <= 3);
        assert_eq!(drawn.iter().collect::<HashSet<_>>().len(), drawn.len());
        assert!(!drawn.contains(&"push".to_string()));
    }
}

#[test]
fn offers_no_pull_request_from_the_branch_it_would_land_on() {
    let status = WorkStatus { dirty: 2, ..on("main") };
    assert_eq!(ids(Some(status), false, false), ["commit"]);
}

#[test]
fn offers_no_pull_request_where_there_is_no_remote_to_resolve_one() {
    let status = WorkStatus {
        default_branch: None,
        ..dirty(1)
    };
    assert_eq!(ids(Some(status), false, false), ["commit"]);
}

fn ahead(ahead_of_base: Option<u32>, dirty: u32) -> Option<WorkStatus> {
    Some(WorkStatus {
        ahead_of_base,
        dirty,
        ..status()
    })
}

#[test]
fn offers_no_pull_request_from_a_branch_holding_nothing_new() {
    assert_eq!(ids(ahead(Some(0), 0), false, false), NONE);
}

#[test]
fn offers_a_pull_request_for_a_fully_pushed_branch() {
    assert_eq!(ids(ahead(Some(3), 0), false, false), ["pr"]);
}

#[test]
fn offers_a_pull_request_for_uncommitted_work_on_an_empty_branch() {
    assert_eq!(ids(ahead(Some(0), 2), false, false), ["commit", "pr"]);
}

#[test]
fn offers_a_pull_request_when_the_base_count_is_unknown() {
    assert_eq!(ids(ahead(None, 0), false, false), ["pr"]);
}

#[test]
fn drops_the_pull_request_button_once_one_exists() {
    assert_eq!(ids(Some(dirty(1)), true, false), ["commit"]);
}

// `ahead` and `upstream` only ever answered "is there anything to push".
#[test]
fn ignores_the_push_counts_entirely() {
    let wire = json!({ "dirty": 0, "branch": "feature", "upstream": null, "ahead": 3, "defaultBranch": "main", "aheadOfBase": 2 });
    let status = serde_json::from_value(wire).unwrap();
    assert_eq!(ids(Some(status), true, true), ["runServer"]);
}

#[test]
fn makes_every_action_a_prompt_of_a_few_words() {
    let all = offers(Some(&dirty(1)), false, true, &defaults());
    assert_eq!(all.len(), 3);
    for offer in all {
        assert!(!offer.prompt.is_empty());
        if offer.builtin == Some(Builtin::RunServer) {
            assert!(offer.prompt.contains("in the background"));
        } else {
            assert!(offer.prompt.split(' ').count() <= 5);
        }
    }
}

#[test]
fn puts_run_server_last_in_the_row() {
    assert_eq!(ids(Some(dirty(1)), false, true), ["commit", "pr", "runServer"]);
}

#[test]
fn offers_run_server_where_git_offers_nothing() {
    for status in [Some(no_branch()), None, Some(on("main"))] {
        assert_eq!(ids(status, false, true), ["runServer"]);
    }
}

#[test]
fn offers_no_run_server_without_a_session() {
    assert_eq!(ids(Some(dirty(1)), false, false), ["commit", "pr"]);
    assert_eq!(ids(None, false, false), NONE);
}

fn custom(id: &str, label: &str, prompt: &str) -> Entry {
    Entry::Custom(Custom {
        id: id.into(),
        label: label.into(),
        prompt: prompt.into(),
    })
}

use Builtin::{Commit, Pr, RunServer};
use Entry::Builtin as Own;

#[test]
fn hides_a_built_in_the_reader_switched_off() {
    let config = [Own(Commit, false), Own(Pr, true), Own(RunServer, true)];
    assert_eq!(ids_of(Some(dirty(1)), false, true, &config), ["pr", "runServer"]);
}

#[test]
fn keeps_a_switched_on_built_ins_rule() {
    assert!(!ids(Some(status()), false, true).contains(&"commit".to_string()));
}

#[test]
fn draws_in_the_readers_order_built_ins_and_their_own_mixed() {
    let config = [
        Own(RunServer, true),
        custom("c1", "Lint", "lint"),
        Own(Commit, true),
        Own(Pr, true),
    ];
    assert_eq!(
        ids_of(Some(dirty(1)), false, true, &config),
        ["runServer", "c1", "commit", "pr"]
    );
}

#[test]
fn draws_a_custom_button_whenever_there_is_a_session_and_never_without() {
    let mut config = defaults();
    config.push(custom("c1", "Lint", "run the linter"));
    assert_eq!(ids_of(None, false, true, &config), ["runServer", "c1"]);
    assert_eq!(ids_of(Some(dirty(1)), false, false, &config), ["commit", "pr"]);
}

#[test]
fn marks_a_custom_button_as_no_built_in() {
    let offers = offers(None, false, true, &[custom("c1", "L", "lint")]);
    assert_eq!(offers[0].builtin, None);
}

#[test]
fn drops_a_custom_button_with_nothing_to_send() {
    assert_eq!(ids_of(None, false, true, &[custom("c1", "Lint", "  \n ")]), NONE);
}

#[test]
fn names_an_unlabelled_custom_button_after_its_prompts_first_words() {
    let config = [custom("c1", "", "  open a draft\npull request please")];
    let offers = offers(None, false, true, &config);
    assert_eq!(offers[0].label, "open a draft");
    assert_eq!(offers[0].prompt, "open a draft\npull request please");
}

#[test]
fn reads_anything_that_is_not_a_list_as_the_defaults() {
    assert_eq!(read(None), defaults());
    for raw in [
        json!(null),
        json!("commit"),
        json!(3),
        json!({ "off": [], "custom": [] }),
    ] {
        assert_eq!(read(Some(&raw)), defaults());
    }
}

#[test]
fn keeps_the_stored_order_and_appends_a_built_in_it_lacks_switched_on() {
    let stored = [custom("c1", "L", "p"), Own(RunServer, false)];
    let raw: Vec<Value> = stored.iter().map(Entry::stored).collect();
    assert_eq!(
        read(Some(&raw.into())),
        [
            custom("c1", "L", "p"),
            Own(RunServer, false),
            Own(Commit, true),
            Own(Pr, true)
        ]
    );
}

#[test]
fn drops_bad_entries_and_repeated_ids_and_fills_missing_fields() {
    let raw = json!([
        { "kind": "builtin", "id": "commit", "on": "yes" },
        { "kind": "builtin", "id": "commit", "on": false },
        { "kind": "builtin", "id": "push" },
        { "kind": "custom", "id": "pr", "label": "x", "prompt": "x" },
        { "kind": "custom", "id": "c1", "label": 5 },
        { "kind": "custom", "id": "", "label": "x", "prompt": "x" },
        { "id": "c2", "label": "no kind", "prompt": "x" },
        "junk",
        { "kind": "builtin", "id": "pr", "on": true },
        { "kind": "builtin", "id": "runServer", "on": true },
    ]);
    assert_eq!(
        read(Some(&raw)),
        [
            Own(Commit, true),
            custom("c1", "", ""),
            Own(Pr, true),
            Own(RunServer, true)
        ]
    );
}

#[test]
fn takes_the_first_three_words() {
    assert_eq!(label_from("run the  tests\tin watch mode"), "run the tests");
    assert_eq!(label_from("   "), "");
}

use dray_core::github::PrMark;
use serde_json::json;

use super::*;
use crate::borrowed::parse_identifier;

fn pr(number: u64, title: &str, branch: &str) -> PrMark {
    serde_json::from_value(json!({
        "number": number,
        "url": format!("https://github.com/monorepo-labs/dray/pull/{number}"),
        "headRefName": branch,
        "isDraft": false,
        "state": "OPEN",
        "checksState": "CLEAR",
        "mergeable": null,
        "mergeStateStatus": null,
        "reviewDecision": null,
        "listing": {
            "title": title,
            "author": "someone",
            "authorAvatar": null,
            "updatedAt": "2026-11-20T00:00:00Z",
            "additions": 0,
            "deletions": 0,
            "commentCount": 0,
            "isCrossRepository": false,
            "viewerDidAuthor": false,
            "reviewRequested": false,
        },
    }))
    .expect("a pull request")
}

fn prs() -> Vec<PrMark> {
    vec![
        pr(1349, "Pull requests page", "branch-1349"),
        pr(12, "Fix the sidebar", "worktree-sidebar-fix"),
        pr(130, "Docs", "branch-130"),
    ]
}

fn found(query: &str) -> Vec<u64> {
    filter_prs(&prs(), query).iter().map(|pr| pr.number).collect()
}

#[test]
fn spells_a_pr_the_way_an_issue_tag_does() {
    let id = pr_identifier(&prs()[0]).expect("an identifier");
    assert_eq!(id, "monorepo-labs/dray#1349");
    assert_eq!(parse_identifier(&id, &|_| false), Some(id));
}

#[test]
fn lists_everything_on_a_bare_hash() {
    assert_eq!(found(""), [1349, 12, 130]);
}

#[test]
fn matches_a_number_from_its_start() {
    assert_eq!(found("13"), [1349, 130]);
}

#[test]
fn matches_title_and_branch_case_aside() {
    assert_eq!(found("PULL"), [1349]);
    assert_eq!(found("sidebar-fix"), [12]);
}

#[test]
fn says_why_the_list_is_empty() {
    assert_eq!(pr_empty_note(None, "", None), "No GitHub repository here.");
    assert!(pr_empty_note(Some("o/r"), "", Some("not_authenticated")).contains("gh auth login"));
    assert_eq!(
        pr_empty_note(Some("o/r"), "", Some("other")),
        "Couldn't read pull requests."
    );
    assert_eq!(pr_empty_note(Some("o/r"), "zz", None), "No pull request matches that.");
    assert_eq!(
        pr_empty_note(Some("o/r"), "", None),
        "No open pull requests in this repository."
    );
}

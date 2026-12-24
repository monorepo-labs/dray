//! Rows as the server sends them, for this crate's tests.

use ui_base::{Value, json};

pub fn pr(number: u64, title: &str, branch: &str, state: &str, draft: bool) -> Value {
    json!({
        "number": number, "url": format!("https://github.com/monorepo-labs/dray/pull/{number}"),
        "headRefName": branch, "isDraft": draft, "state": state, "checksState": "CLEAR",
        "mergeable": null, "mergeStateStatus": null, "reviewDecision": null,
        "listing": {
            "title": title, "author": "ada", "authorAvatar": null, "updatedAt": "2026-12-01T00:00:00Z",
            "additions": 1, "deletions": 1, "commentCount": 0, "isCrossRepository": false, "viewerDidAuthor": true, "reviewRequested": false,
        },
    })
}

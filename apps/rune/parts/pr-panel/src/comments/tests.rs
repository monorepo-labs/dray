//! `prInbox.test.ts`, "picking".

use super::*;

fn comment(id: &str, kind: CommentKind) -> PrComment {
    PrComment {
        id: id.into(),
        author: "ada".into(),
        url: "https://github.com/o/r/pull/7#issuecomment-1".into(),
        created_at: "1".into(),
        kind,
        avatar: None,
        body: String::new(),
        path: None,
        resolved: false,
        replies: Vec::new(),
    }
}

#[test]
fn falls_back_to_link_and_time_where_an_older_server_sent_no_id() {
    let bare = comment("", CommentKind::Comment);
    assert_eq!(comment_key(&bare), "https://github.com/o/r/pull/7#issuecomment-1\u{0}1");
}

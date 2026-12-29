use rune::{Ime, Tx};
use serde_json::{Value, json};
use ui_base::{App, Nav, PanelTab};

use crate::store::{Sent, begin_save, issue, land_read, land_save};
use crate::*;

fn ready(base: &str, draft: &str) -> Ready {
    let mut ready = Ready::new(base);
    ready.edit.replace_text(draft);
    ready
}

fn stale(base: &str, draft: &str) -> Ready {
    Ready {
        stale: true,
        ..ready(base, draft)
    }
}

fn doc(body: Body) -> Doc {
    Doc {
        path: "/a/README.md".into(),
        mode: Mode::View,
        body,
    }
}

/// An app whose every file reads `text`.
fn reading(text: &str) -> App {
    let mut app = App::bare();
    app.answers(&[
        ("read_doc", json!(text)),
        ("save_doc", json!("saved")),
        ("watch_docs", Value::Null),
    ]);
    app
}

fn paths(app: &App, store: &str) -> Vec<String> {
    docs(app, store).iter().map(|d| d.path.clone()).collect()
}

fn body<'a>(app: &'a App, store: &str, path: &str) -> &'a Ready {
    find(app, store, path).and_then(Doc::ready).expect("read already")
}

fn open(app: &mut App, session: &str, path: &str) {
    open_doc(app, session, path, &mut Tx::default());
}

fn typed(app: &mut App, store: &str, path: &str, text: &str) {
    edit(app, store, path).expect("a field").replace_text(text);
}

mod is_dirty {
    use super::*;

    #[test]
    fn is_the_draft_against_what_it_was_made_from_and_nothing_else() {
        assert!(!doc(Body::Ready(ready("hi", "hi"))).dirty());
        assert!(doc(Body::Ready(ready("hi", "hi there"))).dirty());
    }

    #[test]
    fn goes_clean_again_where_the_reader_types_the_file_back() {
        let mut body = ready("hi", "hi there");
        body.edit.replace_text("hi");
        assert!(!doc(Body::Ready(body)).dirty());
    }

    #[test]
    fn says_no_before_the_text_has_arrived_and_where_it_never_will() {
        assert!(!doc(Body::Loading).dirty());
        assert!(!doc(Body::Failed("not a regular file".into())).dirty());
    }
}

mod take_disk {
    use super::*;

    fn after(mut body: Ready, disk: &str) -> (String, String, bool) {
        body.take_disk(disk);
        (body.base.clone(), body.draft().to_string(), body.stale)
    }

    fn is(base: &str, draft: &str, stale: bool) -> (String, String, bool) {
        (base.into(), draft.into(), stale)
    }

    #[test]
    fn takes_the_file_where_the_reader_has_changed_nothing() {
        assert_eq!(after(ready("old", "old"), "new"), is("new", "new", false));
    }

    /// `base` is what the next save sends as `expect`, so moving it would let that save through.
    #[test]
    fn keeps_the_draft_and_its_base_and_flags_it_where_both_sides_moved() {
        assert_eq!(after(ready("old", "mine"), "theirs"), is("old", "mine", true));
    }

    #[test]
    fn leaves_a_doc_already_stale_as_it_was() {
        assert_eq!(after(stale("old", "mine"), "theirs"), is("old", "mine", true));
    }

    #[test]
    fn is_no_news_where_the_file_says_what_it_said() {
        assert_eq!(after(ready("old", "mine"), "old"), is("old", "mine", false));
    }

    #[test]
    fn lowers_a_standing_flag_where_the_file_comes_back_to_base() {
        assert_eq!(after(stale("old", "mine"), "old"), is("old", "mine", false));
    }

    #[test]
    fn keeps_a_standing_flag_while_the_draft_is_still_dirty() {
        assert_eq!(after(stale("old", "mine"), "later"), is("old", "mine", true));
    }

    #[test]
    fn clears_the_flag_once_the_draft_matches_base_again() {
        assert_eq!(after(stale("old", "old"), "theirs"), is("theirs", "theirs", false));
    }
}

/// React's text box holds what is being composed as its value, so the draft is
/// dirty from the first step of it.
mod composing {
    use super::*;

    /// "one", with `text` being composed at its end.
    fn composing(text: &str) -> Ready {
        let mut body = Ready::new("one");
        body.edit.set_caret(3);
        body.edit.ime(&Ime::Preedit(text.into(), None, Vec::new()));
        body
    }

    #[test]
    fn counts_as_an_edit() {
        let body = composing("か");
        assert_eq!(body.draft(), "oneか");
        assert!(doc(Body::Ready(body)).dirty());
    }

    #[test]
    fn is_kept_and_flagged_where_the_file_changes_under_it() {
        let mut body = composing("か");
        body.take_disk("two");
        assert_eq!((&*body.draft(), &*body.base, body.stale), ("oneか", "one", true));
        body.edit.ime(&Ime::Commit("書".into()));
        assert_eq!((&*body.draft(), body.stale), ("one書", true));
    }

    #[test]
    fn stands_over_what_it_replaces() {
        let mut body = Ready::new("one two");
        (body.edit.anchor, body.edit.focus) = (0, 3);
        body.edit.ime(&Ime::Preedit("か".into(), None, Vec::new()));
        assert_eq!(body.draft(), "か two");
    }

    #[test]
    fn goes_where_the_reader_takes_the_file_instead() {
        let mut body = composing("か");
        body.take_disk("two");
        let mut app = App::bare();
        app.answers(&[("read_doc", json!("two"))]);
        put(&mut app, "s", doc(Body::Ready(body)));
        reload_doc(&mut app, "s", "/a/README.md");
        let held = super::body(&app, "s", "/a/README.md");
        assert_eq!(
            (&*held.draft(), held.stale, held.edit.is_composing()),
            ("two", false, false)
        );
    }

    #[test]
    fn is_saved_as_it_reads() {
        let mut app = App::bare();
        put(&mut app, "s", doc(Body::Ready(composing("か"))));
        let sent = begin_save(&mut app, "s", "/a/README.md", false).expect("dirty");
        assert_eq!(sent.text, "oneか");
        land_save(&mut app, sent, Ok(json!("saved")));
        assert!(!find(&app, "s", "/a/README.md").expect("open").dirty());
    }
}

mod docs_belong_to_the_session_they_were_opened_from {
    use super::*;

    #[test]
    fn shows_a_session_its_own_docs_and_nobody_elses() {
        let mut app = reading("# hi");
        open(&mut app, "a", "/a/README.md");
        open(&mut app, "b", "/b/NOTES.md");
        assert_eq!(paths(&app, "a"), ["/a/README.md"]);
        assert_eq!(paths(&app, "b"), ["/b/NOTES.md"]);
        assert_eq!(active(&app, "a").map(|d| &*d.path), Some("/a/README.md"));
        assert_eq!(active(&app, "b").map(|d| &*d.path), Some("/b/NOTES.md"));
    }

    #[test]
    fn closes_only_for_the_session_that_asked() {
        let mut app = reading("# hi");
        open(&mut app, "c", "/shared/DOC.md");
        open(&mut app, "d", "/shared/DOC.md");
        close_doc(&mut app, "d", "/shared/DOC.md");
        assert!(paths(&app, "d").is_empty());
        assert_eq!(paths(&app, "c"), ["/shared/DOC.md"]);
    }

    /// React's "opens nothing with no session": here a caller with none has no
    /// id to pass, so what is left to hold is that none is on screen.
    #[test]
    fn a_page_with_no_session_has_no_docs() {
        let mut app = App::bare();
        assert_eq!(session(&app), None);
        app.nav.session = Some("a".into());
        assert_eq!(session(&app), None, "the new-task page keeps the last session's id");
        app.nav.page = ui_base::Page::Task;
        assert_eq!(session(&app), Some("a"));
    }

    #[test]
    fn a_deleted_session_takes_every_draft_of_its_own() {
        let mut app = reading("# hi");
        open(&mut app, "a", "/a/README.md");
        open(&mut app, "b", "/a/README.md");
        sync_doc(&mut app, &files_key("a"), "/a/X.md", "x");
        sync_doc(&mut app, &library_key("a"), "/a/Y.md", "y");
        forget(&mut app, "a");
        for store in ["a".to_string(), files_key("a"), library_key("a")] {
            assert!(paths(&app, &store).is_empty());
        }
        assert_eq!(paths(&app, "b"), ["/a/README.md"]);
    }
}

mod files_view_drafts {
    use super::*;

    const PATH: &str = "/r/NOTES.md";

    #[test]
    fn keeps_a_draft_through_a_reread_and_holds_the_close_until_answered() {
        let mut app = App::bare();
        let store = files_key("s");
        sync_doc(&mut app, &store, PATH, "one");
        assert!(paths(&app, "s").is_empty());

        typed(&mut app, &store, PATH, "one!");
        sync_doc(&mut app, &store, PATH, "two");
        let held = body(&app, &store, PATH);
        assert_eq!((&*held.draft(), &*held.base, held.stale), ("one!", "one", true));

        assert!(hold_file_close(&mut app, "s", PATH));
        assert_eq!(file_close_question(&app), Some(("s", PATH)));
        assert_eq!(answer_file_close(&mut app, false), None);
        assert_eq!(paths(&app, &store), [PATH]);

        assert!(hold_file_close(&mut app, "s", PATH));
        assert_eq!(answer_file_close(&mut app, true), Some(("s".into(), PATH.into())));
        assert!(paths(&app, &store).is_empty());
    }

    #[test]
    fn closes_a_clean_file_at_once_and_drops_its_doc() {
        let mut app = App::bare();
        let store = files_key("s");
        sync_doc(&mut app, &store, PATH, "a");
        sync_doc(&mut app, &store, PATH, "b");
        let held = body(&app, &store, PATH);
        assert_eq!((&*held.draft(), &*held.base, held.stale), ("b", "b", false));
        assert!(!hold_file_close(&mut app, "s", PATH));
        assert!(paths(&app, &store).is_empty());
    }

    #[test]
    fn a_read_from_before_a_save_does_not_undo_it() {
        let mut app = App::bare();
        let store = files_key("s");
        sync_doc(&mut app, &store, PATH, "one");
        typed(&mut app, &store, PATH, "two");
        let sent = begin_save(&mut app, &store, PATH, false).expect("dirty");
        land_save(&mut app, sent, Ok(json!("saved")));
        sync_doc(&mut app, &store, PATH, "one");
        assert_eq!(body(&app, &store, PATH).draft(), "two");
        sync_doc(&mut app, &store, PATH, "three");
        assert_eq!(body(&app, &store, PATH).draft(), "three");
        close_doc(&mut app, &store, PATH);
        sync_doc(&mut app, &store, PATH, "three");
        assert_eq!(paths(&app, &store), [PATH]);
    }

    #[test]
    fn a_save_sent_under_the_question_keeps_the_file_open() {
        let mut app = App::bare();
        let store = files_key("s");
        sync_doc(&mut app, &store, PATH, "a");
        typed(&mut app, &store, PATH, "ab");
        assert!(hold_file_close(&mut app, "s", PATH));
        begin_save(&mut app, &store, PATH, false);
        assert_eq!(answer_file_close(&mut app, true), None);
        assert_eq!(file_close_question(&app), None);
        assert_eq!(paths(&app, &store), [PATH]);
    }

    #[test]
    fn a_close_during_a_save_is_held_without_asking() {
        let mut app = App::bare();
        let store = files_key("s");
        sync_doc(&mut app, &store, PATH, "a");
        typed(&mut app, &store, PATH, "ab");
        begin_save(&mut app, &store, PATH, false);
        assert!(hold_file_close(&mut app, "s", PATH));
        assert_eq!(file_close_question(&app), None);
    }
}

/// The rest of `useDocs.ts`, which React has no tests for.
mod saving {
    use super::*;

    const PATH: &str = "/a/README.md";

    fn dirty(draft: &str) -> App {
        let mut app = reading("one");
        open(&mut app, "s", PATH);
        typed(&mut app, "s", PATH, draft);
        app
    }

    fn begin(app: &mut App, force: bool) -> Option<Sent> {
        begin_save(app, "s", PATH, force)
    }

    #[test]
    fn typing_during_a_save_stays_dirty() {
        let mut app = dirty("two");
        let sent = begin(&mut app, false).expect("sent");
        assert_eq!((&*sent.text, sent.expect.as_deref()), ("two", Some("one")));
        typed(&mut app, "s", PATH, "two, more");
        land_save(&mut app, sent, Ok(json!("saved")));
        let held = body(&app, "s", PATH);
        assert_eq!((&*held.base, &*held.draft(), held.saving), ("two", "two, more", false));
    }

    #[test]
    fn a_second_save_while_one_is_out_does_nothing() {
        let mut app = dirty("two");
        assert!(begin(&mut app, false).is_some());
        assert!(begin(&mut app, true).is_none());
    }

    #[test]
    fn a_stale_doc_is_saved_only_by_force_which_expects_nothing() {
        let mut app = dirty("two");
        let sent = begin(&mut app, false).expect("sent");
        land_save(&mut app, sent, Ok(json!("stale")));
        assert!(body(&app, "s", PATH).stale);
        assert!(begin(&mut app, false).is_none());
        let sent = begin(&mut app, true).expect("forced");
        assert_eq!(sent.expect, None);
        land_save(&mut app, sent, Ok(json!("saved")));
        let held = body(&app, "s", PATH);
        assert_eq!((&*held.base, held.stale, held.saving), ("two", false, false));
    }

    #[test]
    fn a_failed_save_says_why_and_keeps_the_draft() {
        let mut app = dirty("two");
        let sent = begin(&mut app, false).expect("sent");
        land_save(&mut app, sent, Err(json!("No file at this path.")));
        let held = body(&app, "s", PATH);
        assert_eq!(held.save_error.as_deref(), Some("No file at this path."));
        assert_eq!((&*held.draft(), held.saving), ("two", false));
    }

    #[test]
    fn an_answer_for_a_doc_closed_and_opened_again_lands_nowhere() {
        let mut app = dirty("two");
        let sent = begin(&mut app, false).expect("sent");
        close_doc(&mut app, "s", PATH);
        open(&mut app, "s", PATH);
        land_save(&mut app, sent, Ok(json!("saved")));
        assert_eq!(body(&app, "s", PATH).base, "one");
    }

    #[test]
    fn discarding_takes_the_file() {
        let mut app = dirty("two");
        reload_doc(&mut app, "s", PATH);
        assert!(!find(&app, "s", PATH).is_some_and(Doc::dirty));
    }
}

mod opening {
    use super::*;

    #[test]
    fn an_open_doc_is_brought_forward_and_not_read_again() {
        let mut app = reading("one");
        open(&mut app, "s", "/A.md");
        open(&mut app, "s", "/B.md");
        app.nav = Nav::default();
        typed(&mut app, "s", "/A.md", "mine");
        app.answers(&[("read_doc", json!("two"))]);
        open(&mut app, "s", "/A.md");
        assert_eq!(active(&app, "s").map(|d| &*d.path), Some("/A.md"));
        assert_eq!(app.nav.panel, Some(PanelTab::Docs));
        let held = body(&app, "s", "/A.md");
        assert_eq!((&*held.draft(), &*held.base, held.stale), ("mine", "one", false));
    }

    #[test]
    fn a_failed_first_read_is_tried_again_by_refresh() {
        let mut app = App::bare();
        open(&mut app, "s", "/A.md");
        assert!(matches!(active(&app, "s").map(|d| &d.body), Some(Body::Failed(_))));
        app.answers(&[("read_doc", json!("back"))]);
        refresh_active(&mut app, "s");
        assert_eq!(body(&app, "s", "/A.md").draft(), "back");
    }

    #[test]
    fn a_failed_reread_leaves_the_doc_and_says_why() {
        let mut app = reading("one");
        open(&mut app, "s", "/A.md");
        app.answers(&[]);
        refresh_active(&mut app, "s");
        let held = body(&app, "s", "/A.md");
        assert_eq!(&*held.draft(), "one");
        assert!(held.save_error.is_some());
    }

    /// The Files view does the opposite.
    #[test]
    fn closing_the_active_doc_shows_the_next_else_the_previous() {
        let mut app = reading("one");
        for path in ["/A.md", "/B.md", "/C.md"] {
            open(&mut app, "s", path);
        }
        select_doc(&mut app, "s", "/B.md");
        close_doc(&mut app, "s", "/B.md");
        assert_eq!(active(&app, "s").map(|d| &*d.path), Some("/C.md"));
        close_doc(&mut app, "s", "/C.md");
        assert_eq!(active(&app, "s").map(|d| &*d.path), Some("/A.md"));
        close_doc(&mut app, "s", "/A.md");
        assert!(active(&app, "s").is_none());
    }

    #[test]
    fn closing_another_doc_leaves_the_active_one() {
        let mut app = reading("one");
        open(&mut app, "s", "/A.md");
        open(&mut app, "s", "/B.md");
        close_doc(&mut app, "s", "/A.md");
        assert_eq!(active(&app, "s").map(|d| &*d.path), Some("/B.md"));
    }
}

mod late {
    use super::*;

    fn land(app: &mut App, seq: u64) {
        let take = |body: &mut Body, reply: Result<String, String>| {
            *body = Body::Ready(Ready::new(reply.expect("text")));
        };
        land_read(app, "s", "/A.md", seq, take, Ok(json!("old news")));
    }

    #[test]
    fn a_read_overtaken_by_a_newer_one_is_dropped() {
        let mut app = reading("one");
        open(&mut app, "s", "/A.md");
        let seq = issue(&mut app, "s", "/A.md");
        app.answers(&[("read_doc", json!("two"))]);
        refresh_active(&mut app, "s");
        land(&mut app, seq);
        assert_eq!(body(&app, "s", "/A.md").draft(), "two");
    }

    #[test]
    fn a_read_overtaken_by_a_save_is_dropped() {
        let mut app = reading("one");
        open(&mut app, "s", "/A.md");
        let seq = issue(&mut app, "s", "/A.md");
        typed(&mut app, "s", "/A.md", "mine");
        let sent = begin_save(&mut app, "s", "/A.md", false).expect("to save");
        land(&mut app, seq);
        assert!(body(&app, "s", "/A.md").saving);
        land_save(&mut app, sent, Ok(json!("saved")));
        assert_eq!(body(&app, "s", "/A.md").base, "mine");
    }

    #[test]
    fn a_read_landing_after_a_close_and_reopen_is_dropped() {
        let mut app = reading("one");
        open(&mut app, "s", "/A.md");
        let seq = issue(&mut app, "s", "/A.md");
        close_doc(&mut app, "s", "/A.md");
        land(&mut app, seq);
        assert!(docs(&app, "s").is_empty());
        open(&mut app, "s", "/A.md");
        land(&mut app, seq);
        assert_eq!(body(&app, "s", "/A.md").draft(), "one");
    }

    #[test]
    fn nothing_reads_over_a_save_under_way() {
        let mut app = reading("one");
        open(&mut app, "s", "/A.md");
        typed(&mut app, "s", "/A.md", "mine");
        let sent = begin_save(&mut app, "s", "/A.md", false).expect("to save");
        app.answers(&[("read_doc", json!("mine"))]);
        refresh_doc(&mut app, "s", "/A.md");
        sync_doc(&mut app, "s", "/A.md", "mine");
        assert_eq!(body(&app, "s", "/A.md").base, "one");
        land_save(&mut app, sent, Ok(json!("saved")));
        let held = body(&app, "s", "/A.md");
        assert_eq!((&*held.base, held.saving, held.stale), ("mine", false, false));
    }

    #[test]
    fn the_caret_goes_to_the_end_of_a_text_taken_from_disk() {
        let mut held = Ready::new("one");
        assert_eq!(held.edit.focus, 0);
        held.take_disk("one more");
        assert_eq!(held.edit.focus, 8);
    }
}

#[test]
fn each_server_watches_its_own_open_docs() {
    let mut app = reading("one");
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = heard.clone();
    app.answer_elsewhere(move |server, cmd, args| {
        seen.lock()
            .unwrap()
            .push((server.to_string(), cmd.to_string(), args["paths"].clone()));
        Ok(json!("two"))
    });
    app.nav.page = ui_base::Page::Task;
    app.nav.session = Some("s1".into());
    open(&mut app, "s1", "dray://vps/r/a.md");
    watch(&mut app);
    watch(&mut app);
    let watched = |heard: &[(String, String, Value)]| heard.iter().filter(|(_, c, _)| c == "watch_docs").count();
    let last = heard
        .lock()
        .unwrap()
        .iter()
        .rfind(|(_, c, _)| c == "watch_docs")
        .cloned();
    assert_eq!(last.unwrap(), ("vps".into(), "watch_docs".into(), json!(["/r/a.md"])));
    assert_eq!(watched(&heard.lock().unwrap()), 1, "the same set is asked for once");
}

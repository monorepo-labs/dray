use super::*;

fn tab(url: &str, error: Option<&str>) -> Tab {
    Tab {
        id: 7,
        url: url.into(),
        active: true,
        error: error.map(Into::into),
        ..Default::default()
    }
}

fn page(id: i64, active: bool) -> Tab {
    Tab {
        id,
        url: format!("https://{id}.test/"),
        active,
        ..Default::default()
    }
}

fn pane(session: &str) -> Pane {
    Pane {
        session: session.into(),
        tab: None,
    }
}

const REFUSED: Option<&str> = Some("net::ERR_CONNECTION_REFUSED");
const EMPTY: Option<&str> = Some("net::ERR_EMPTY_RESPONSE");

#[test]
fn a_dropped_forward_names_the_session_and_its_real_port() {
    let mut web = Web::default();
    web.serves(52011, "remote", 3000, true);
    let dead = web
        .stopped(&tab("http://localhost:52011/", EMPTY), Some("bot"), 0)
        .expect("stopped");
    assert_eq!(
        (dead.port, dead.session.as_deref(), dead.retrying),
        (3000, Some("remote"), false)
    );
}

#[test]
fn a_refused_port_here_is_the_browsers_own_where_nothing_recorded_it() {
    let web = Web::default();
    let dead = |here| {
        web.stopped(&tab("http://localhost:4000/", REFUSED), here, 0)
            .expect("stopped")
    };
    assert_eq!(
        (dead(Some("mine")).port, dead(Some("mine")).session.as_deref()),
        (4000, Some("mine"))
    );
    // A remote session's browser on this machine's port: nobody to ask.
    assert_eq!(dead(None).session, None);
}

#[test]
fn other_failures_other_hosts_and_healthy_pages_are_not_stopped() {
    let web = Web::default();
    let gone = |url, error| web.stopped(&tab(url, error), Some("mine"), 0);
    assert_eq!(gone("http://localhost:4001/", EMPTY), None);
    assert_eq!(gone("https://example.com/", REFUSED), None);
    assert_eq!(gone("https://localhost:4001/", REFUSED), None);
    assert_eq!(gone("http://localhost:4001/", None), None);
}

#[test]
fn a_retry_keeps_the_page_and_its_clock() {
    let mut web = Web::default();
    let failed = tab("http://localhost:4000/", REFUSED);
    web.land("mine", vec![failed.clone()], 100);
    let retry = Tab {
        loading: true,
        ..tab("http://localhost:4000/", None)
    };
    web.land("mine", vec![retry.clone()], 200);
    let dead = web.stopped(&retry, Some("mine"), 200).expect("still stopped");
    assert_eq!((dead.since, dead.retrying), (100, true));
    web.land("mine", vec![failed.clone()], 300);
    assert_eq!(web.stopped(&failed, Some("mine"), 300).map(|s| s.since), Some(100));
    let back = tab("http://localhost:4000/", None);
    web.land("mine", vec![back], 400);
    assert_eq!(web.stopped(&retry, Some("mine"), 400), None);
}

#[test]
fn a_stopped_page_wears_no_colour() {
    let web = Web::default();
    let white = |error| Tab {
        background: Some("rgb(255, 255, 255)".into()),
        ..tab("http://localhost:4002/", error)
    };
    assert_eq!(web.colour(&white(REFUSED)), None);
    assert_eq!(web.colour(&white(None)), Some([255; 3]));
    assert_eq!(rgb("rgba(12, 34, 56, 0.5)"), [12, 34, 56]);
}

fn profiles(per_task: bool, sessions: &[(&str, &str)], spaces: &[(&str, &str)]) -> Profiles {
    let map = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let named = |id: &str, name: &str| Profile {
        id: id.into(),
        name: name.into(),
    };
    Profiles {
        per_task,
        profiles: vec![named("default", "Default"), named("work", "Work")],
        sessions: map(sessions),
        spaces: map(spaces),
    }
}

#[test]
fn every_session_is_on_the_shared_profile_by_default() {
    assert_eq!(profiles(false, &[], &[]).of("a", None), "default");
    assert_eq!(profiles(true, &[], &[]).of("a", None), "task");
}

#[test]
fn a_pick_wins_over_the_setting_either_way() {
    let sessions = [("a", "work"), ("b", "task")];
    assert_eq!(profiles(true, &sessions, &[]).of("a", None), "work");
    assert_eq!(profiles(false, &sessions, &[]).of("b", None), "task");
    assert_eq!(profiles(false, &[("a", "gone")], &[]).of("a", None), "default");
}

#[test]
fn a_spaces_profile_stands_over_the_setting_and_under_a_pick() {
    let spaces = [("Client", "work"), ("Lab", "task")];
    let state = |per_task| profiles(per_task, &[("b", "default")], &spaces);
    assert_eq!(state(true).of("a", Some("Client")), "work");
    assert_eq!(state(true).of("b", Some("Client")), "default");
    assert_eq!(state(false).of("a", Some("Lab")), "task");
    assert_eq!(state(true).of("a", None), "task");
    assert_eq!(
        profiles(false, &[], &[("Client", "gone")]).usual(Some("Client")),
        "default"
    );
}

#[test]
fn a_new_page_takes_the_blank_that_asked_for_it() {
    let mut web = Web::default();
    let first = web.new_blank("s");
    web.set_draft(&pane("s"), Some("a.test".into()));
    web.opens("s", "https://a.test", true, Some(first));
    assert_eq!(web.opening("s"), Some("https://a.test"));
    // The reader moves to another blank while the page is being made.
    let second = web.new_blank("s");
    assert_eq!(web.opening("s"), None);
    web.land("s", vec![page(1, true)], 0);
    assert_eq!(
        web.blanks("s"),
        Blanks {
            ids: vec![second],
            active: Some(second)
        }
    );
    assert_eq!(web.draft(&pane("s")), None);
}

#[test]
fn a_page_nobody_asked_for_takes_the_blank_on_screen() {
    let mut web = Web::default();
    web.new_blank("s");
    web.land("s", vec![page(1, true)], 0);
    assert_eq!(web.blanks("s"), Blanks::default());
    assert_eq!(web.current(&pane("s")).map(|t| t.id), Some(1));
}

#[test]
fn a_failed_open_says_why_until_the_next() {
    let mut web = Web::default();
    let id = web.new_blank("s");
    web.opens("s", "https://a.test", true, Some(id));
    web.open_failed("s", "https://a.test", Some(id), "no browser".into());
    assert_eq!(web.errors["s"], "no browser");
    assert_eq!(web.opening("s"), None);
    web.opens("s", "https://b.test", true, Some(id));
    assert!(web.errors.is_empty());
}

#[test]
fn each_tab_keeps_its_own_draft_and_the_field_follows() {
    let mut web = Web::default();
    let at = pane("s");
    web.fields.insert(at.key(), Field::default());
    let first = web.new_blank("s");
    web.set_draft(&at, Some("first".into()));
    web.new_blank("s");
    assert_eq!(web.fields[&at.key()].edit.text, "");
    web.pick_blank("s", first);
    assert_eq!(web.fields[&at.key()].edit.text, "first");
    web.leave_blanks("s");
    web.know("s", vec![page(1, true)], 0);
    assert_eq!(web.fields[&at.key()].edit.text, "https://1.test/");
}

#[test]
fn a_parked_page_waits_in_its_blank_until_picked() {
    let mut web = Web::default();
    let kept = ParkedPage {
        url: "https://a.test".into(),
        title: "A".into(),
        ..Default::default()
    };
    let id = web.add_blank("s", Some(kept.clone()));
    assert_eq!(web.blanks("s").active, None);
    assert_eq!(web.parked("s", id), Some(&kept));
    assert_eq!(web.pick_blank("s", id), Some(kept));
    assert_eq!(web.parked("s", id), None);
}

#[test]
fn a_driven_tab_is_worded_after_the_newest_verb_and_held_past_the_last() {
    let mut web = Web::default();
    web.drive(1, Some(7), Some("wait"), 0);
    web.drive(2, Some(7), Some("click"), 10);
    assert_eq!(web.driven(7), Some("Agent is clicking"));
    web.drive(2, None, None, 20);
    assert_eq!(web.driven(7), Some("Agent is waiting on the page"));
    web.drive(1, None, None, 30);
    assert_eq!(web.driven(7), Some("Agent is using this tab"));
    assert_eq!(web.undrive(31), Some(8_030));
    assert_eq!(web.undrive(8_030), None);
    assert_eq!(web.driven(7), None);
}

#[test]
fn a_verb_that_never_ends_lets_go_after_a_minute() {
    let mut web = Web::default();
    web.drive(1, Some(7), Some("new_verb"), 0);
    assert_eq!(web.driven(7), Some("Agent is using this tab"));
    assert_eq!(web.undrive(59_999), Some(60_000));
    assert_eq!(web.undrive(60_000), None);
}

#[test]
fn a_recording_counts_from_when_it_was_first_heard_of() {
    let mut web = Web::default();
    web.record("s", Some(7), 100);
    web.record("s", Some(7), 900);
    assert_eq!(web.recorded("s"), Some((7, 100)));
    web.record("s", None, 1000);
    assert_eq!(web.recorded("s"), None);
}

#[test]
fn sessions_not_named_keep_their_space() {
    let mut web = Web::default();
    let file = |web: &mut Web, id: &str, space: Option<&str>| web.file_spaces([(id.into(), space.map(Into::into))]);
    assert!(file(&mut web, "a", Some("Client")));
    assert!(file(&mut web, "b", Some("Lab")));
    assert!(!file(&mut web, "a", Some("Client")));
    assert_eq!(web.spaces.len(), 2);
    assert!(file(&mut web, "a", None));
    assert_eq!(web.spaces.keys().collect::<Vec<_>>(), ["b"]);
}

/// `blankTabs.test.ts`: leaving a blank tab for a page.
#[test]
fn a_blank_left_with_nothing_typed_in_it_closes() {
    let mut web = Web::default();
    web.new_blank("s");
    web.leave_blank("s");
    assert_eq!((web.blanks("s").ids, web.blanks("s").active), (vec![], None));
}

#[test]
fn a_blank_left_with_an_address_half_typed_stays() {
    let mut web = Web::default();
    let id = web.new_blank("s");
    web.set_draft(&pane("s"), Some("exam".into()));
    web.leave_blank("s");
    assert_eq!((web.blanks("s").ids, web.blanks("s").active), (vec![id], None));
    web.pick_blank("s", id);
    assert_eq!(web.draft(&pane("s")), Some("exam"));
    web.close_blank("s", id);
    assert_eq!(web.draft(&pane("s")), None);
}

#[test]
fn a_blank_left_with_its_page_on_the_way_stays() {
    let mut web = Web::default();
    let id = web.new_blank("s");
    web.opens("s", "https://example.com", true, Some(id));
    web.leave_blank("s");
    assert_eq!(web.blanks("s").ids, [id]);
}

#[test]
fn a_page_that_could_not_be_filled_says_so_until_it_goes() {
    let mut web = Web::default();
    assert!(!web.unfilled("s".into(), false), "nothing to redraw");
    assert!(web.unfilled("s".into(), true));
    assert!(web.errors["s"].contains("Reload"));
    assert!(web.unfilled("s".into(), false) && web.errors.is_empty());
    web.errors.insert("s".into(), "no browser".into());
    assert!(!web.unfilled("s".into(), false));
    assert_eq!(web.errors["s"], "no browser", "another error stays");
}

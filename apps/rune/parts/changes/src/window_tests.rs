//! What only a window shows: what is drawn again, and where a list is left.

use std::cell::Cell;

use rune::{El, Runtime, WheelEvent};
use ui_base::store::fixture::{event_json, session_json};
use ui_base::{App, Page, PanelTab, Part, Place, Reply, Value, View, fixture, json, offscreen};

use crate::panel::BUILT;
use crate::{Changes, held, state};

/// The app's frame: whichever screens a test asks for, side by side.
struct Stage;

#[derive(Default)]
struct Up(Vec<&'static str>);

impl Part for Stage {
    fn id(&self) -> &'static str {
        "stage"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Frame => {
                let up = app.part::<Up>().map_or(&[][..], |u| &u.0[..]);
                let screens = up.iter().filter_map(|name| {
                    app.draw(match *name {
                        "panel" => Place::Panel(PanelTab::Changes, "working"),
                        id => return Some(card(app, id)),
                    })
                });
                let boxes = screens.map(|s| rune::col().grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(s));
                Some(rune::row().w_full().h_full().children(boxes))
            }
            Place::PickHead(PICK) => Some(rune::text("picker")),
            _ => None,
        }
    }
}

/// A Diff view as `splits` draws one: at rest, what was last built stands.
fn card(app: &App, id: &'static str) -> El {
    let key = if id == PICK { "pick:tab" } else { "changes" };
    let rests = ui_splits::of(app).is_some_and(|s| s.panes.rests("working", key));
    DRAWN.set(DRAWN.get() + !rests as u64);
    rune::memo::memo_unverified(format!("card/{id}"), DRAWN.get(), || {
        rune::col()
            .w_full()
            .h_full()
            .children(app.draw(Place::View(View::Changes, id)))
    })
}

/// The pane's scroll.
const CODE: &str = "changes/diff/working";
/// A bot row's tab on the same session.
const PICK: &str = "pick:tab:working";
const EDITED: &str = "src/file_01.rs";

thread_local! {
    /// Reads of the working tree so far.
    static TREES: Cell<usize> = const { Cell::new(0) };
    static DRAWN: Cell<u64> = const { Cell::new(0) };
    /// Whether the chat begins inside its turn.
    static CUT: Cell<bool> = const { Cell::new(false) };
}

/// Sixty files of two hundred lines, every one new but the second, whose hundredth changed.
fn many(cmd: &str, args: &Value) -> Reply {
    Ok(match cmd {
        "head_tree" => json!("tree"),
        "changes_since" => {
            TREES.set(TREES.get() + 1);
            let file = |i| {
                json!({ "path": format!("src/file_{i:02}.rs"), "oldPath": null, "status": "added",
                "added": 200, "removed": 0, "binary": false })
            };
            json!({ "base": args["baseline"], "head": "now", "added": 1, "removed": 0,
                "files": (0..60).map(file).collect::<Vec<_>>() })
        }
        "file_change" => {
            let lines: String = (0..200)
                .map(|i| format!("let line_{i} = {};\n", args["path"]))
                .collect();
            let old = (args["path"] == EDITED).then(|| lines.replace("line_100 ", "before "));
            json!({ "oldText": old, "newText": lines, "unreadable": null })
        }
        "get_session_by_id" => {
            let mut tail = session_json("working", "Port it", "2026-01-01T00:00:00Z", Value::Null);
            let prompt = json!({ "type": "user_message", "text": "Go", "baseline": "tree" });
            tail["events"] = json!([event_json("working", "p", 1, prompt)]);
            tail["olderBefore"] = Value::Null;
            if CUT.get() {
                let said = json!({ "type": "assistant_text", "text": "Still at it" });
                tail["events"] = json!([event_json("working", "q", 2, said)]);
                tail["olderBefore"] = json!(40);
            }
            tail
        }
        _ => json!([]),
    })
}

fn window(up: &[&'static str]) -> Runtime<App> {
    static PARTS: &[&dyn Part] = &[&Stage, &Changes];
    let mut app = App::with_parts(PARTS);
    fixture::world(&mut app);
    let every = [
        "head_tree",
        "changes_since",
        "file_change",
        "log_commits",
        "log_branch_commits",
        "get_session_by_id",
        "mark_session_read",
    ];
    app.answer_with(&every, many);
    app.open("working");
    (app.nav.page, app.nav.view) = (Page::Task, View::Changes);
    app.nav.panel = Some(PanelTab::Changes);
    let mut window = offscreen(app);
    show(&mut window, up);
    window
}

fn show(window: &mut Runtime<App>, up: &[&'static str]) {
    let up = up.to_vec();
    window.update(move |app, _| app.part_mut::<Up>().0 = up.clone());
    settle(window);
}

/// Each read lands on its own frame, and what it moves asks for the next.
fn settle(window: &mut Runtime<App>) {
    for _ in 0..12 {
        window.frame(0.1);
    }
}

fn says(window: &Runtime<App>, words: &str) -> usize {
    let all = window.elements();
    all.iter().filter(|e| e.text.as_deref() == Some(words)).count()
}

/// How many diffs have line `n` drawn: numbers go many to a text.
fn numbered(window: &Runtime<App>, n: &str) -> usize {
    let all = window.elements();
    let has = |text: &str| text.lines().any(|line| line.trim() == n);
    all.iter().filter(|e| e.text.as_deref().is_some_and(has)).count()
}

fn at(window: &Runtime<App>, key: &str) -> f64 {
    window.scroll_offset_f64(key).map_or(-1.0, |at| at.1)
}

#[test]
fn the_diff_view_comes_back_where_it_was_left() {
    let mut window = window(&["working"]);
    let (list, code) = ("changes/working/working", CODE);
    window.wheel(100.0, 300.0, -400.0);
    window.wheel(800.0, 300.0, -900.0);
    settle(&mut window);
    let left = (at(&window, list), at(&window, code));
    assert!(left.0 > 100.0 && left.1 > 100.0, "{left:?}");
    show(&mut window, &[]);
    show(&mut window, &["working"]);
    let back = (at(&window, list), at(&window, code));
    assert!(
        (left.0 - back.0).abs() < 1.0 && (left.1 - back.1).abs() < 1.0,
        "{left:?} {back:?}"
    );
}

#[test]
fn the_panel_comes_back_where_it_was_left() {
    let mut window = window(&["panel"]);
    let list = "changes/files/working";
    window.wheel(100.0, 300.0, -400.0);
    settle(&mut window);
    let left = at(&window, list);
    assert!(left > 100.0);
    show(&mut window, &[]);
    show(&mut window, &["panel"]);
    assert!((left - at(&window, list)).abs() < 1.0);
}

#[test]
fn a_turn_still_missing_its_prompt_is_not_said_to_have_no_snapshot() {
    CUT.set(true);
    let window = window(&["panel"]);
    CUT.set(false);
    assert!(window.state.store.chats["working"].begins_inside());
    assert_eq!(says(&window, "Reading the working tree…"), 1);
}

/// `right-panel` keeps a tab it leaves drawn, and only hides it.
#[test]
fn a_tab_left_behind_another_reads_nothing_until_it_is_back() {
    let mut window = window(&["panel"]);
    let turn_to = |window: &mut Runtime<App>, tab| {
        window.update(move |app, _| app.nav.panel = Some(tab));
        settle(window);
    };
    // A turn of its own starts from its own tree, which is read at once.
    let prompt = |window: &mut Runtime<App>, seq: u64| {
        window.update(move |app, _| {
            let said = json!({ "type": "user_message", "text": "Go", "baseline": format!("tree {seq}") });
            let event = event_json("working", &format!("p{seq}"), seq, said);
            app.store.event("agent_event", &event);
        });
        settle(window);
    };
    let first = TREES.get();
    prompt(&mut window, 2);
    assert_eq!(TREES.get(), first + 1, "on screen, a new turn is read");
    turn_to(&mut window, PanelTab::Pull);
    prompt(&mut window, 3);
    assert_eq!(TREES.get(), first + 1, "behind another, it is not");
    turn_to(&mut window, PanelTab::Changes);
    assert_eq!(TREES.get(), first + 2, "what it missed");
}

/// Presses the `n`th fold from the top left, by its words.
fn press_fold(window: &mut Runtime<App>, n: usize) {
    let all = window.elements();
    let mut folds: Vec<_> = all
        .iter()
        .filter(|e| e.text.as_deref().is_some_and(|t| t.ends_with("unmodified lines")) && e.accessible_name.is_some())
        .map(|e| e.rect)
        .collect();
    folds.sort_by(|a, b| (a[0], a[1]).partial_cmp(&(b[0], b[1])).unwrap());
    folds.dedup();
    let [x, y, _, h] = folds[n];
    window.pointer_move(x + 4.0, y + h / 2.0);
    window.pointer_down(x + 4.0, y + h / 2.0);
    window.pointer_up(x + 4.0, y + h / 2.0);
    settle(window);
}

#[test]
fn an_open_file_is_drawn_again_only_when_it_moved() {
    let mut window = window(&["panel"]);
    let paths: Vec<_> = (1..21).map(|i| format!("src/file_{i:02}.rs")).collect();
    window.update(move |app, _| {
        let paths: Vec<_> = paths.iter().map(String::as_str).collect();
        state(app).panels.entry("working".into()).or_default().open(&paths);
    });
    settle(&mut window);
    assert_eq!(held(&window.state).reads.files.len(), 20);
    let built = BUILT.get();
    assert!(built >= 20, "{built}");
    window.update(|app, _| {
        let word = json!({ "type": "assistant_text", "text": "word" });
        app.store.event("agent_event", &event_json("working", "w", 2, word));
    });
    settle(&mut window);
    assert_eq!(BUILT.get(), built);

    assert_eq!(numbered(&window, "50"), 19, "the edited file folds its own");
    press_fold(&mut window, 0);
    assert_eq!(BUILT.get(), built + 1, "the pressed one alone");
    assert_eq!(numbered(&window, "50"), 20, "the fold's lines are out");
}

#[test]
fn a_press_in_one_of_two_diffs_opens_that_one() {
    let mut window = window(&["working", PICK]);
    window.update(|app, _| {
        for view in state(app).views.values_mut() {
            view.pick_file(EDITED);
        }
    });
    settle(&mut window);
    let opened = |w: &Runtime<App>, id: &str| held(&w.state).reads.files[&(id.to_string(), None)].opened.clone();
    let folded = ui_code::Opened::default();
    assert_eq!(
        (opened(&window, "working"), opened(&window, PICK)),
        (folded.clone(), folded.clone())
    );
    let all = says(&window, "96 unmodified lines");
    assert!(all >= 2, "{all}");
    press_fold(&mut window, 0);
    assert_ne!(opened(&window, "working"), folded);
    assert_eq!(opened(&window, PICK), folded);
}

#[test]
fn a_picked_tab_is_its_own_screen_and_opens_fresh() {
    let mut window = window(&["working", PICK]);
    assert_eq!(says(&window, "picker"), 1);
    // Both list the files and both draw the first one's lines.
    assert_eq!(says(&window, "file_03.rs"), 2);
    let views = |w: &Runtime<App>| {
        let mut all: Vec<_> = held(&w.state).views.keys().cloned().collect();
        all.sort();
        all
    };
    assert_eq!(views(&window), [PICK, "working"]);
    show(&mut window, &["working"]);
    assert_eq!(views(&window), ["working"]);
    assert!(held(&window.state).reads.files.keys().all(|(id, _)| id == "working"));
}

#[test]
fn a_redraw_leaves_a_scroll_alone() {
    let mut window = window(&["working"]);
    for (x, key) in [(100.0, "changes/working/working"), (800.0, CODE)] {
        let mut notch = WheelEvent::new(0.0, -400.0).at(x, 300.0);
        (notch.notch, notch.precise) = (true, false);
        window.wheel_event(notch);
        for _ in 0..3 {
            window.frame(0.016);
        }
        let begun = at(&window, key);
        assert!(begun > 0.0 && begun < 390.0, "{key} is mid-glide: {begun}");
        for _ in 0..30 {
            window.update(|app, _| app.store.list_version += 1);
            window.frame(0.016);
        }
        assert!((at(&window, key) - 400.0).abs() < 1.0, "{key}: {}", at(&window, key));
    }
}

#[test]
fn a_page_over_a_picked_tab_keeps_its_place() {
    let mut window = window(&[PICK]);
    window.wheel(100.0, 300.0, -400.0);
    settle(&mut window);
    let list = format!("changes/working/{PICK}");
    let left = at(&window, &list);
    assert!(left > 100.0);
    let mut turn = |page, up: &[&'static str]| {
        window.update(move |app, _| app.nav.page = page);
        show(&mut window, up);
        let kept = held(&window.state).views.contains_key(PICK);
        (kept, at(&window, &list))
    };
    assert!(turn(Page::Pulls, &[]).0);
    let (_, back) = turn(Page::Task, &[PICK]);
    assert!((back - left).abs() < 1.0, "{back} {left}");
    // Another tab of the row is lit as the page goes.
    assert!(turn(Page::Pulls, &[]).0);
    assert!(!turn(Page::Task, &[]).0);
}

#[test]
fn the_chord_steps_every_diff_view_on_screen() {
    let mut window = window(&["working", PICK]);
    window.update(|app, _| assert!(crate::view::step(app, 1)));
    let tabs: Vec<_> = held(&window.state).views.values().map(|v| v.tab()).collect();
    assert_eq!(tabs, [Some(crate::SubTab::Branch); 2]);
    show(&mut window, &[]);
    window.update(|app, _| assert!(!crate::view::step(app, 1)));
}

/// The Diff view in a split card of its own beside the chat, whose group is lit or not.
fn light(window: &mut Runtime<App>, lit: bool) {
    window.update(move |app, _| {
        let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
        panes.light("working", lit.then(|| "chat".into()));
    });
    settle(window);
}

#[test]
fn a_card_at_rest_hears_no_chord_and_reads_again_once_lit() {
    for (id, card) in [("working", "changes"), (PICK, "pick:tab")] {
        let mut window = window(&[id]);
        window.update(move |app, _| {
            app.nav.view = View::Chat;
            let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
            panes.add("working", "chat", card, ui_splits::panes::Side::Right);
        });
        light(&mut window, true);
        window.update(|app, _| assert!(crate::view::step(app, 1)));
        light(&mut window, false);
        window.update(|app, _| assert!(!crate::view::step(app, 1)));
        assert_eq!(held(&window.state).views[id].tab(), Some(crate::SubTab::Branch));

        // Nothing the agent did moved, and the reader's own edits may have.
        let waits = |window: &Runtime<App>| {
            let working = (id.to_string(), crate::reads::Slot::Working);
            held(&window.state).reads.ranges[&working].waits()
        };
        assert!(!waits(&window), "{id} reads at rest");
        light(&mut window, true);
        assert!(waits(&window), "{id} does not read again");
        window.update(|app, _| assert!(crate::view::step(app, 1)));
    }
}

#[test]
fn a_view_left_behind_another_tab_rests_until_it_is_back() {
    let mut window = window(&["working"]);
    let waits = |window: &Runtime<App>| {
        let working = ("working".to_string(), crate::reads::Slot::Working);
        held(&window.state).reads.ranges[&working].waits()
    };
    let turn = |window: &mut Runtime<App>, view| {
        window.update(move |app, _| app.nav.view = view);
        settle(window);
    };
    turn(&mut window, View::Chat);
    window.update(|app, _| assert!(!crate::view::step(app, 1)));
    assert!(!waits(&window));

    // A card of the same view goes, and the one behind the chat is still there.
    window.update(|app, _| {
        let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
        panes.add("working", "chat", "changes", ui_splits::panes::Side::Right);
    });
    light(&mut window, true);
    show(&mut window, &["working", "working"]);
    assert!(waits(&window));
    window.update(|app, _| {
        app.part_mut::<ui_splits::Splits>().panes.remove("working", "changes");
    });
    show(&mut window, &["working"]);
    assert!(!waits(&window), "it reads behind the chat");
    turn(&mut window, View::Changes);
    assert!(waits(&window), "it does not read again");
}

#[test]
fn a_tooltip_shows_on_the_one_diff_view_pointed_at() {
    let mut window = window(&["working", PICK]);
    let all = window.elements();
    let named = |e: &&rune::ElementInfo| e.accessible_name.as_deref() == Some("Unified view");
    let toggles: Vec<_> = all.iter().filter(named).map(|e| e.rect).collect();
    assert_eq!(toggles.len(), 2);
    let [x, y, w, h] = toggles[0];
    window.pointer_move(x + w / 2.0, y + h / 2.0);
    settle(&mut window);
    assert_eq!(says(&window, "Unified view"), 1);
}

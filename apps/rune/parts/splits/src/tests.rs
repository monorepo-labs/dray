use rune::{Key, KeyEvent, Mods, PhysicalKeyCode as Code, Runtime, col, el};
use ui_base::json;
use ui_base::store::split::GROUPS_KEY;
use ui_base::{Typing, fixture, offscreen};
use ui_splits::panes::Side;

use ui_base::store::split::EMPTY_VIEW;
use ui_splits::session;

use super::*;

/// The parts round this one, each a plain box.
struct Rest;

/// How many times a tab's body was drawn, and any box mounted.
#[derive(Default)]
struct Drawn(Cell<u32>, u32);

impl Part for Rest {
    fn id(&self) -> &'static str {
        "rest"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<Drawn>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let key = match place {
            Place::View(view, id) => format!("{view:?} {id}"),
            Place::Composer(_) => return Some(el().key("composer").w_full().h(100.0)),
            Place::TabBody(row, key) => {
                let drawn = &app.part::<Drawn>().expect("made in init").0;
                drawn.set(drawn.get() + 1);
                format!("body {row} {key}")
            }
            Place::WebPane(row, page) => format!("page {row} {page}"),
            Place::Page(Page::NewTask) => "new-task".into(),
            Place::Sidebar => {
                let row = session::grip(el().key("row").w_full().h(28.0), "done", "Done");
                return Some(row.on_press(|app: &mut App, tx: &mut Tx| app.act(Action::Open("done".into()), tx)));
            }
            _ => return None,
        };
        let button = el().key(format!("{key}/button")).size(80.0, 24.0).role("button");
        let button = button.on_press(|app: &mut App| app.now += 1);
        let boxed = col().key(key).w_full().h_full().child(button);
        Some(boxed.on_mount(|app: &mut App, _: &mut Tx| app.part_mut::<Drawn>().1 += 1))
    }
}

fn app() -> App {
    let mut app = App::with_parts(&[&part_shell::Shell, &Splits, &Rest]);
    fixture::world(&mut app);
    app.answer_with(&["get_session_by_id"], |_, _| Err(json!("offline")));
    app
}

fn window(app: App) -> Runtime<App> {
    let mut rt = offscreen(app);
    settle(&mut rt);
    rt
}

/// `idle` over `done`, with `site` to their right, `idle` focused.
fn grid() -> Runtime<App> {
    let mut app = app();
    let group = json!([{ "id": 1, "columns": [["idle", "done"], ["site"]], "space": null }]);
    app.prefs.set(GROUPS_KEY, group);
    app.open("idle");
    window(app)
}

/// `idle` with a card for each of `keys` right of its chat.
fn cards(keys: &[&str]) -> Runtime<App> {
    let mut app = app();
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    keys.iter().for_each(|k| panes.add("idle", "chat", k, Side::Right));
    panes.light("idle", Some("chat".into()));
    app.open("idle");
    window(app)
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn rect(rt: &Runtime<App>, key: &str) -> Option<[f32; 4]> {
    let all = rt.elements();
    let shown = all.iter().filter(|e| e.key.as_deref() == Some(key));
    shown.map(|e| e.rect).find(|r| r[2] > 0.0 && r[3] > 0.0)
}

fn middle(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key).unwrap_or_else(|| panic!("no {key}"));
    (x + w / 2.0, y + h / 2.0)
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = middle(rt, key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn drag(rt: &mut Runtime<App>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    for i in 1..=4 {
        let at = |a: f32, b: f32| a + (b - a) * i as f32 / 4.0;
        rt.pointer_move(at(from.0, to.0), at(from.1, to.1));
        rt.frame(1.0 / 60.0);
    }
}

fn selected(rt: &Runtime<App>) -> &str {
    rt.state.nav.session.as_deref().unwrap_or_default()
}

fn columns(rt: &Runtime<App>) -> Vec<Vec<String>> {
    groups::active(&rt.state).map(|g| g.columns).unwrap_or_default()
}

fn typed(rt: &mut Runtime<App>, session: &str, text: &str) {
    let typing = Typing {
        session: Some(session.into()),
        text: text.into(),
        ..Typing::default()
    };
    rt.update(|app, tx| app.act(Action::Typed(typing), tx));
}

fn chord(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

fn press_digit(rt: &mut Runtime<App>, digit: char, code: Code) {
    rt.key_with(chord(Key::Command(digit), accel(true)), code, None);
}

fn accel(alt: bool) -> Mods {
    Mods {
        cmd: true,
        alt,
        ..Mods::default()
    }
}

#[test]
fn a_grid_draws_every_pane_and_shares_one_panel() {
    let rt = grid();
    for id in ["idle", "done", "site"] {
        assert!(rect(&rt, &format!("Chat {id}")).is_some(), "{id}");
    }
    let (idle, site) = (rect(&rt, "pane/idle").unwrap(), rect(&rt, "pane/site").unwrap());
    assert!(site[0] > idle[0] && site[3] > idle[3] * 1.9, "{idle:?} {site:?}");
    assert_eq!(rt.state.nav.group.as_deref(), Some("group:1"));
    assert_eq!(rt.state.panes.chat_floor, 0.0);
}

#[test]
fn a_press_in_a_pane_focuses_it_ahead_of_what_it_lands_on() {
    let mut rt = grid();
    let visit = rt.state.nav.visit;
    press(&mut rt, "Chat site/button");
    assert_eq!(selected(&rt), "site");
    assert_eq!(rt.state.nav.visit, visit, "it was on screen all along");
    // As the sidebar opens one, of the grid and then from outside it.
    rt.update(|app, tx| app.act(Action::Open("idle".into()), tx));
    assert_eq!(rt.state.nav.visit, visit, "so was that one");
    assert_eq!(columns(&rt).len(), 2);
    rt.update(|app, tx| app.act(Action::Open("nobody-knows".into()), tx));
    assert_eq!(rt.state.nav.visit, visit + 1);
}

#[test]
fn closing_a_pane_does_not_focus_it_and_the_last_pair_dissolves() {
    let mut rt = grid();
    press(&mut rt, "pane/site/close");
    assert_eq!(
        (selected(&rt), columns(&rt)),
        ("idle", vec![vec!["idle".into(), "done".into()]])
    );
    press(&mut rt, "pane/idle/close");
    assert_eq!(selected(&rt), "done", "the focused one hands the focus on");
    assert!(columns(&rt).is_empty());
    assert_eq!(rt.state.panes.chat_floor, CHAT_MIN);
}

#[test]
fn nothing_fades_or_slides_as_a_pane_goes() {
    let mut rt = grid();
    let (x, y) = middle(&rt, "pane/site/close");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..2 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rect(&rt, "pane/site"), None);
    let whole = rect(&rt, "split-view").unwrap()[2];
    assert_eq!(rect(&rt, "pane/idle").unwrap()[2], whole);
}

#[test]
fn a_header_dragged_onto_another_pane_moves_it_and_a_short_drag_does_not() {
    let mut rt = grid();
    let from = middle(&rt, "pane/done/header");
    drag(&mut rt, from, (from.0 + 3.0, from.1));
    assert!(ui_splits::of(&rt.state).unwrap().held.is_none());
    rt.pointer_up(from.0 + 3.0, from.1);
    let [x, y, w, h] = rect(&rt, "pane/site").unwrap();
    let foot = (x + w / 2.0, y + h * 0.9);
    drag(&mut rt, from, foot);
    let held = ui_splits::of(&rt.state).unwrap().held.clone().expect("in hand");
    assert_eq!(held.title, "Fix the flaky login test");
    assert!(rect(&rt, "session-ghost").is_some());
    assert!(rect(&rt, "drop-zone").is_some());
    rt.pointer_up(foot.0, foot.1);
    settle(&mut rt);
    assert_eq!(columns(&rt), [vec!["idle"], vec!["site", "done"]]);
    assert_eq!(selected(&rt), "done");
    assert!(rect(&rt, "session-ghost").is_none());
}

#[test]
fn a_side_drop_previews_the_whole_column() {
    let mut rt = grid();
    let from = middle(&rt, "pane/site/header");
    let [x, y, _, h] = rect(&rt, "pane/done").unwrap();
    drag(&mut rt, from, (x + 8.0, y + h / 2.0));
    let zone = rect(&rt, "drop-zone").unwrap();
    assert!(zone[3] > h * 1.9, "{zone:?}");
}

#[test]
fn digits_focus_a_pane_and_close_takes_the_focused_one() {
    let mut rt = grid();
    // By rows: idle, site, done.
    press_digit(&mut rt, '2', Code::Digit2);
    settle(&mut rt);
    assert_eq!(selected(&rt), "site");
    press_digit(&mut rt, '7', Code::Digit7);
    assert_eq!(selected(&rt), "site");
    rt.key(chord(Key::Command('w'), accel(false)));
    settle(&mut rt);
    assert_eq!(columns(&rt), [["idle", "done"]]);
    assert_eq!(selected(&rt), "idle");
}

#[test]
fn a_rebound_digit_row_is_kept() {
    let mut rt = grid();
    let mods = ui_base::Mods {
        alt: true,
        shift: true,
        ..Default::default()
    };
    rt.state.set_digit_mods(DigitRow::PaneFocus, Some(mods));
    let alt = if cfg!(target_os = "macos") { "⌥" } else { "Alt" };
    assert_eq!(keys::caps(&rt.state, 3).concat(), [alt, "Shift", "3"]);
    // The old chord reaches nothing.
    press_digit(&mut rt, '2', Code::Digit2);
    settle(&mut rt);
    assert_eq!(selected(&rt), "idle");
}

#[test]
fn the_others_give_way_while_the_focused_ones_composer_holds_words() {
    let mut rt = grid();
    typed(&mut rt, "idle", "And");
    assert_eq!(rt.state.part::<State>().unwrap().typed.as_deref(), Some("idle"));
    typed(&mut rt, "done", "");
    assert_eq!(rt.state.part::<State>().unwrap().typed.as_deref(), Some("idle"));
    typed(&mut rt, "idle", "");
    assert_eq!(rt.state.part::<State>().unwrap().typed, None);
}

#[test]
fn a_task_deleted_leaves_its_group() {
    let mut rt = grid();
    rt.update(|app, _| {
        app.store.sessions.retain(|i| i.session_id != "done");
        app.store.list_version += 1;
    });
    settle(&mut rt);
    assert_eq!(columns(&rt), [["idle"], ["site"]]);
    let saved = rt.state.prefs.get(GROUPS_KEY).unwrap().to_string();
    assert!(!saved.contains("done"), "{saved}");
}

#[test]
fn another_servers_list_judges_no_group() {
    let mut rt = grid();
    rt.update(|app, _| {
        app.store.lists_read = ["vps".to_string()].into();
        app.store.sessions.clear();
        app.store.list_version += 1;
    });
    settle(&mut rt);
    let saved = rt.state.prefs.get(GROUPS_KEY).unwrap().to_string();
    assert!(saved.contains("done"), "{saved}");
}

#[test]
fn cards_share_the_width_equally_until_a_gap_is_dragged() {
    let mut rt = cards(&["changes", "file:/a.rs"]);
    let width = |rt: &Runtime<App>, key: &str| rect(rt, key).unwrap()[2];
    let (chat, changes) = (width(&rt, "main-sheet"), width(&rt, "split/changes"));
    assert!(
        (chat - changes).abs() < 1.0 || chat >= CHAT_MIN - 1.0,
        "{chat} {changes}"
    );
    assert!(rect(&rt, "Changes idle").is_some());
    assert!(rect(&rt, "body idle file:/a.rs").is_some());

    let file = width(&rt, "split/file:/a.rs");
    let at = middle(&rt, "split-gap/changes|file:/a.rs/handle");
    drag(&mut rt, at, (at.0 - 40.0, at.1));
    rt.pointer_up(at.0 - 40.0, at.1);
    settle(&mut rt);
    assert!((width(&rt, "split/changes") - (changes - 40.0)).abs() < 1.0);
    assert!((width(&rt, "split/file:/a.rs") - (file + 40.0)).abs() < 1.0);
    assert!((width(&rt, "main-sheet") - chat).abs() < 1.0, "the rest hold still");
}

#[test]
fn cards_on_their_floors_leave_the_rest_to_the_others() {
    let rt = cards(&["task:done", "changes"]);
    let width = |key: &str| rect(&rt, key).unwrap()[2];
    let whole = ui_base::kit::frame::split_host()[2] - 2.0 * panes::GAP;
    // A third each would leave the two chats under their floor.
    assert!(whole / 3.0 < CHAT_MIN, "{whole}");
    let all = ["main-sheet", "split/task:done", "split/changes"].map(width);
    let want = [CHAT_MIN, CHAT_MIN, whole - 2.0 * CHAT_MIN];
    assert!(
        all.iter().zip(want).all(|(a, b)| (a - b).abs() < 1.0),
        "{all:?} {want:?}"
    );
}

#[test]
fn a_gap_stops_at_either_cards_floor() {
    assert_eq!(cards::traded(400.0, 800.0, [200.0, 200.0], -300.0), Some(200.0));
    assert_eq!(cards::traded(400.0, 800.0, [360.0, 200.0], 500.0), Some(600.0));
    assert_eq!(cards::traded(250.0, 500.0, [360.0, 200.0], 10.0), None);
}

#[test]
fn a_cards_cross_puts_its_tab_back() {
    let mut rt = cards(&["changes"]);
    press(&mut rt, "split/changes/close");
    assert!(rect(&rt, "split/changes").is_none());
    assert_eq!(rt.state.panes.share, (1.0, 0.0));
}

#[test]
fn a_page_closes_by_its_own_bar_and_a_task_is_read_as_a_pane() {
    let mut rt = cards(&["page:3", "task:done"]);
    assert!(rect(&rt, "split/page:3/header").is_none());
    assert!(rect(&rt, "page idle 3").is_some());
    assert_eq!(rt.state.part::<State>().unwrap().seen, ["done"]);
    rt.update(|app, tx| app.act(Action::ClosePane("idle".into(), "page:3".into()), tx));
    settle(&mut rt);
    assert!(rect(&rt, "page idle 3").is_none());
    assert!(rect(&rt, "Chat done").is_some());
}

#[test]
fn a_task_held_over_the_new_tasks_column_opens_there() {
    let mut app = app();
    app.nav.page = Page::NewTask;
    let mut rt = window(app);
    let [x, y, w, h] = rect(&rt, "over").unwrap();
    rt.update(|app, _| {
        app.part_mut::<ui_splits::Splits>().held = Some(session::Held {
            session: "done".into(),
            title: "Fix".into(),
            at: [x + w / 2.0, y + h / 2.0],
            over: Some(session::Target {
                session: EMPTY_VIEW.into(),
                region: ui_base::store::split::Region::Left,
            }),
        });
    });
    settle(&mut rt);
    assert_eq!(
        rect(&rt, "drop-zone").unwrap()[2],
        w,
        "whole, whatever side the pointer is on"
    );
}

#[test]
fn a_drag_too_short_for_runes_slop_opens_nothing() {
    let mut app = app();
    app.open("idle");
    let mut rt = window(app);
    let (x, y) = middle(&rt, "row");
    drag(&mut rt, (x, y), (x + 5.0, y + 5.0));
    assert!(ui_splits::of(&rt.state).unwrap().held.is_some());
    rt.pointer_up(x + 5.0, y + 5.0);
    settle(&mut rt);
    assert_eq!(selected(&rt), "idle");
    press(&mut rt, "row");
    assert_eq!(selected(&rt), "done");
}

#[test]
fn cards_at_rest_stay_mounted_and_are_drawn_again_once_lit() {
    let mut app = app();
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    for key in ["changes", "pick:1", "page:3"] {
        panes.add("idle", "chat", key, Side::Left);
    }
    panes.add("idle", "chat", "file:/a", Side::Right);
    panes.light("idle", Some("chat".into()));
    app.open("idle");
    let mut rt = window(app);
    let light = |rt: &mut Runtime<App>, lead: Option<&str>| {
        rt.update(|app, _| {
            app.part_mut::<ui_splits::Splits>()
                .panes
                .light("idle", lead.map(Into::into));
        });
        settle(rt);
    };
    let all = ["Changes idle", "body idle pick:1", "page idle 3", "body idle file:/a"];
    let mounts = |rt: &Runtime<App>| rt.state.part::<Drawn>().map_or(0, |d| d.1);
    let was = mounts(&rt);
    let main = rect(&rt, "main-sheet").unwrap();
    light(&mut rt, None);
    assert_eq!(mounts(&rt), was);
    all.iter().for_each(|key| assert_eq!(rect(&rt, key), None, "{key}"));
    let alone = rect(&rt, "main-sheet").unwrap();
    assert!(alone[0] < main[0] && alone[2] > main[2]);
    let drawn = |rt: &Runtime<App>| rt.state.part::<Drawn>().map_or(0, |d| d.0.get());
    let before = drawn(&rt);
    rt.update(|app, _| app.now += 1);
    settle(&mut rt);
    assert_eq!(drawn(&rt), before, "a card at rest was drawn");
    light(&mut rt, Some("chat"));
    assert_eq!(mounts(&rt), was);
    all.iter().for_each(|key| assert!(rect(&rt, key).is_some(), "{key}"));
    assert!(drawn(&rt) > before);
}

#[test]
fn a_card_moved_across_the_chat_is_the_same_card() {
    let mut rt = cards(&["changes", "file:/a.rs"]);
    let mounts = |rt: &Runtime<App>| rt.state.part::<Drawn>().map_or(0, |d| d.1);
    let was = mounts(&rt);
    let left = |rt: &Runtime<App>, key: &str| rect(rt, key).unwrap()[0];
    let mut place = |key: &'static str, to: usize| {
        rt.update(move |app, _| {
            let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
            panes.move_in("idle", "chat", key, to);
        });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        ["split/changes", "main-sheet", "split/file:/a.rs"].map(|key| left(&rt, key))
    };
    let [changes, chat, file] = place("changes", 0);
    assert!(changes < chat && chat < file, "{changes} {chat} {file}");
    let [changes, chat, file] = place("file:/a.rs", 0);
    assert!(file < changes && changes < chat, "{changes} {chat} {file}");
    let [changes, chat, file] = place("changes", 2);
    assert!(file < chat && chat < changes, "{changes} {chat} {file}");
    assert_eq!(mounts(&rt), was, "a card was made again");
}

#[test]
fn a_grid_comes_down_over_the_settled_list_and_is_kept() {
    let mut rt = grid();
    let saved = |rt: &Runtime<App>| rt.state.prefs.get(GROUPS_KEY).cloned();
    let kept = saved(&rt);
    rt.update(|app, _| app.nav.settled = true);
    settle(&mut rt);
    assert!(groups::shown(&rt.state).is_some(), "the list has not landed");
    rt.update(|app, _| app.store.settled = Some(Vec::new()));
    settle(&mut rt);
    assert!(groups::shown(&rt.state).is_none() && groups::composer_target(&rt.state).is_none());
    assert!(rect(&rt, "Chat idle").is_some() && rect(&rt, "Chat site").is_none());
    assert_eq!((saved(&rt), selected(&rt)), (kept, "idle"));
    rt.update(|app, _| app.nav.settled = false);
    settle(&mut rt);
    assert!(rect(&rt, "Chat site").is_some());
}

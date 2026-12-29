//! Going from one place to another, with every part there: the first frame is the last.

use std::collections::BTreeMap;

use rune::{Key, KeyEvent, Mods, Runtime, Tx};
use ui_base::kit::At;
use ui_base::{Action, App, Page, View, snapshot};

use crate::world;

const FRAME: f64 = 1.0 / 60.0;

fn frames(rt: &mut Runtime<App>, n: usize) {
    for _ in 0..n {
        rt.frame(FRAME);
    }
}

fn window(feed: bool) -> Runtime<App> {
    let mut app = App::bare();
    world::fill(&mut app);
    app.turn_feed(feed, &mut Tx::default());
    let mut rt = snapshot::headless(app);
    frames(&mut rt, 90);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key, more: impl FnOnce(&mut Mods)) {
    let mut mods = Mods {
        cmd: true,
        ctrl: cfg!(not(target_os = "macos")),
        ..Mods::default()
    };
    more(&mut mods);
    rt.key(KeyEvent { key, mods });
}

/// What moves for reasons of its own: a face, and the chat's thumb, whose length
/// goes by rows Rune measures as they come near.
const OWN: [&str; 2] = ["/#!face", "/scroll-bar"];

/// What is on screen: where each thing is, how strongly it is drawn, and in what colours.
fn seen(rt: &Runtime<App>) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    for e in rt.elements() {
        let [_, _, w, h] = e.visible;
        // Nothing to see: a button only a hover shows, and the box that widens its reach.
        let unseen = w <= 0.0 || h <= 0.0 || e.opacity < 0.02 || e.path.ends_with("/reach");
        if unseen || e.loop_phase.is_some() || OWN.iter().any(|own| e.path.contains(own)) {
            continue;
        }
        let rect = e.visible.map(|v| (v * 2.0).round() / 2.0);
        let colour = |c: Option<rune::Color>| c.map(|c| [c.r, c.g, c.b, c.a].map(|v| (v * 50.0).round() as i32));
        let text = e.text.clone().unwrap_or_default();
        let ink = if text.is_empty() { None } else { colour(e.text_color) };
        let fill = colour(Some(e.fill).filter(|c| c.a > 0.02));
        let name = format!("{}{}", e.path, if e.exiting { " (leaving)" } else { "" });
        all.insert(name, format!("{rect:?} at {:.1} {text:?} {ink:?} {fill:?}", e.opacity));
    }
    all
}

/// What `go` leaves moving: the first frame after it against the one a second on.
fn moves(rt: &mut Runtime<App>, go: impl FnOnce(&mut Runtime<App>)) -> Vec<String> {
    go(rt);
    frames(rt, 1);
    let first = seen(rt);
    frames(rt, 60);
    let last = seen(rt);
    let mut out = Vec::new();
    for (k, v) in &first {
        match last.get(k) {
            None => out.push(format!("goes   {k} {v}")),
            Some(l) if l != v => out.push(format!("turns  {k}\n         {v}\n         {l}")),
            _ => {}
        }
    }
    out.extend(
        last.iter()
            .filter(|(k, _)| !first.contains_key(*k))
            .map(|(k, v)| format!("comes  {k} {v}")),
    );
    out
}

type Go = fn(&mut Runtime<App>);
type Step = (&'static str, Go);

fn act(rt: &mut Runtime<App>, action: Action) {
    // As a press does it, so what follows is a change the reader made.
    rt.update(move |app, tx| {
        tx.animated();
        app.act(action, tx);
    });
}

fn open(rt: &mut Runtime<App>, id: &str) {
    act(rt, Action::Open(id.into()));
}

fn key(rt: &mut Runtime<App>, k: &str) {
    press(rt, Key::Text(k.into()), |_| {});
}

fn shifted(rt: &mut Runtime<App>, k: &str) {
    press(rt, Key::Text(k.into()), |m| m.shift = true);
}

const STEPS: &[Step] = &[
    ("bot to a task", |rt| open(rt, "working")),
    ("a task to a task", |rt| open(rt, "done")),
    ("a tab beside it", |rt| act(rt, Action::Show(View::Changes))),
    ("another", |rt| act(rt, Action::Show(View::Files))),
    ("tab to tab", |rt| shifted(rt, "{")),
    ("tab to tab again", |rt| shifted(rt, "{")),
    ("and on", |rt| shifted(rt, "}")),
    ("back to the chat", |rt| act(rt, Action::Show(View::Chat))),
    ("the panel opens", |rt| key(rt, "e")),
    ("a task with a panel to one without", |rt| open(rt, "idle")),
    ("and back", |rt| open(rt, "done")),
    ("a panel to the bot's", |rt| open(rt, "bot-chat")),
    ("the bot's panel opens", |rt| key(rt, "e")),
    ("the bot's panel shuts", |rt| key(rt, "e")),
    ("the bot's panel opens again", |rt| key(rt, "e")),
    ("one panel to another", |rt| open(rt, "done")),
    ("the panel shuts", |rt| key(rt, "e")),
    ("the sidebar shuts", |rt| key(rt, "b")),
    ("the sidebar opens", |rt| key(rt, "b")),
    ("the panel's side", |rt| {
        press(rt, Key::Text("e".into()), |m| m.alt = true)
    }),
    ("the panel opens there", |rt| key(rt, "e")),
    ("the sidebar shuts beside it", |rt| key(rt, "b")),
    ("the sidebar opens beside it", |rt| key(rt, "b")),
    ("another project's task", |rt| open(rt, "site")),
    ("a new task", |rt| key(rt, "n")),
    ("issues", |rt| key(rt, "i")),
    ("pull requests", |rt| key(rt, "p")),
    ("whose pull requests", |rt| rt.click("pulls/people/mine")),
    ("a bot's chat from there", |rt| open(rt, "bot-chat")),
    ("the feed", |rt| key(rt, "j")),
    ("a task from the feed", |rt| open(rt, "done")),
    ("the feed again", |rt| key(rt, "j")),
    ("settings", |rt| key(rt, ",")),
];

/// Presses `key` as a hand does: the pointer is there first, and its hover with it.
fn tap(rt: &mut Runtime<App>, key: &str) -> Vec<String> {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_move(x, y);
    frames(rt, 60);
    moves(rt, |rt| rt.click(key))
}

/// Every page of Settings, down the list and back up it.
fn pages(rt: &Runtime<App>) -> Vec<String> {
    let keys = rt.elements().into_iter().filter_map(|e| e.key);
    let mut tabs: Vec<_> = keys.filter(|k| k.starts_with("settings/tab/")).collect();
    tabs.dedup();
    let back: Vec<_> = tabs.iter().rev().skip(1).cloned().collect();
    [tabs, back].concat()
}

/// Fails with what moved, by step.
fn still(moved: Vec<(String, Vec<String>)>) {
    let said: Vec<String> = moved
        .iter()
        .filter(|(_, m)| !m.is_empty())
        .map(|(name, m)| format!("{name}: {} moved\n  {}", m.len(), m[..m.len().min(6)].join("\n  ")))
        .collect();
    assert!(said.is_empty(), "{}", said.join("\n"));
}

#[test]
fn the_first_frame_of_a_new_place_is_its_last() {
    let mut rt = window(true);
    still(
        STEPS
            .iter()
            .map(|(name, go)| (name.to_string(), moves(&mut rt, go)))
            .collect(),
    );
}

#[test]
fn a_page_of_settings_comes_up_whole() {
    let mut rt = window(true);
    key(&mut rt, ",");
    frames(&mut rt, 60);
    let pages = pages(&rt);
    assert!(pages.len() > 30, "{pages:?}");
    let mut moved: Vec<_> = pages.iter().map(|page| (page.clone(), tap(&mut rt, page))).collect();
    // From one that fits its window, too: a longer one's scroll bar takes room beside it.
    for page in pages[..pages.len() / 2].iter().filter(|p| *p != "settings/tab/about") {
        tap(&mut rt, "settings/tab/about");
        moved.push((format!("{page} from a short one"), tap(&mut rt, page)));
    }
    moved.push(("shut".into(), tap(&mut rt, "settings/back")));
    still(moved);
}

/// The panes beside each other in a group, whose panel is sized by it.
#[test]
fn a_split_comes_up_whole() {
    let mut rt = window(true);
    rt.update(|app, _| {
        app.prefs.set(
            ui_base::store::split::GROUPS_KEY,
            ui_base::json!([{ "id": 1, "columns": [["idle", "done"]], "space": null }]),
        );
        for id in ["idle", "done", "working"] {
            app.prefs.set(&format!("ade.rightPanelWidth.{id}"), 900.0);
        }
    });
    open(&mut rt, "working");
    key(&mut rt, "e");
    frames(&mut rt, 60);
    let to = |rt: &mut Runtime<App>, id: &str| moves(rt, |rt| open(rt, id));
    let mut moved = vec![("into it".to_string(), to(&mut rt, "idle"))];
    assert!(rt.state.nav.group.is_some());
    moved.push(("its panel".into(), moves(&mut rt, |rt| key(rt, "e"))));
    moved.push(("out of it".into(), to(&mut rt, "working")));
    moved.push(("and back".into(), to(&mut rt, "idle")));
    still(moved);
}

/// What is still running in one place ends with it: a menu coming up, a pane let go.
#[test]
fn nothing_is_carried_into_the_next_place() {
    let starts: [Step; 3] = [
        ("a menu", |rt| {
            rt.update(|app, tx| {
                tx.animated();
                app.open_menu("tabs/plus", At::Key("tabs/plus".into(), rune::Side::Bottom));
            });
        }),
        ("a dialog", |rt| rt.click("way/New bot")),
        ("a pane", |rt| {
            rt.state.panes.sidebar.press();
            rt.state.panes.sidebar.pull(-200.0);
            rt.state.panes.sidebar.release();
        }),
    ];
    let mut moved = Vec::new();
    for (name, start) in starts {
        let mut rt = window(true);
        open(&mut rt, "done");
        frames(&mut rt, 60);
        start(&mut rt);
        frames(&mut rt, 3);
        moved.push((
            format!("{name}, then a task"),
            moves(&mut rt, |rt| {
                rt.update(|app, _| app.nav.page = Page::Task);
                open(rt, "idle");
            }),
        ));
    }
    still(moved);
}

/// How many of the first frames after `go` differ from the one before, in what is at `of`.
fn stages(rt: &mut Runtime<App>, of: &str, go: impl FnOnce(&mut Runtime<App>)) -> usize {
    go(rt);
    let mut last = BTreeMap::new();
    let mut new = 0;
    for _ in 0..12 {
        frames(rt, 1);
        let mut now = seen(rt);
        if !of.is_empty() {
            // Sideways alone, as a thumb goes: any press dips it, and takes its tooltip away.
            now.retain(|path, _| path.contains(of) && !path.contains("tip"));
            now.values_mut().for_each(|at| at.truncate(at.find(',').unwrap_or(0)));
        }
        new += usize::from(now != last);
        last = now;
    }
    new
}

#[test]
fn what_the_reader_opens_still_moves() {
    // Where it is from, and what is pressed there.
    let steps: [(&str, Go, &str); 4] = [
        ("a menu", |_| {}, "composer/model"),
        // Over the page it is asked from: from another, that page comes up with it.
        ("a dialog", |rt| key(rt, "n"), "way/New bot"),
        ("a worktree of its own", |rt| key(rt, "n"), "new-task/worktree"),
        (
            "a switch",
            |rt| {
                key(rt, ",");
                frames(rt, 30);
                rt.click("settings/tab/appearance");
            },
            "",
        ),
    ];
    for (name, from, at) in steps {
        let mut rt = window(true);
        open(&mut rt, "done");
        frames(&mut rt, 60);
        from(&mut rt);
        frames(&mut rt, 60);
        let switch = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .find(|e| e.role == "switch")
                .and_then(|e| e.key)
        };
        let at = match at {
            "" => switch(&rt).expect("a switch on the page"),
            at => at.to_string(),
        };
        // What is pressed is itself what moves, or has something else come up.
        let of = match name {
            "a menu" | "a dialog" => String::new(),
            _ => at.rsplit('/').next().unwrap_or(&at).to_string(),
        };
        // Its hover is over before the press, and counts for nothing.
        let (x, y) = rt.find(&at).unwrap_or_else(|| panic!("no {at}"));
        rt.pointer_move(x, y);
        frames(&mut rt, 60);
        let stages = stages(&mut rt, &of, |rt| rt.click(&at));
        assert!(stages > 4, "{name} lands at once: {stages}");
    }
}

/// The whole app with the Feed off is the one from before there was a Feed.
#[test]
fn the_feeds_row_and_key_come_and_go_with_its_switch() {
    let mut rt = window(false);
    let row = |rt: &Runtime<App>| rt.find("way/Feed").is_some();
    let page = rt.state.nav.page;
    key(&mut rt, "j");
    frames(&mut rt, 2);
    assert_eq!((row(&rt), rt.state.nav.page), (false, page));
    rt.update(|app, tx| app.turn_feed(true, tx));
    frames(&mut rt, 2);
    assert!(row(&rt));
    key(&mut rt, "j");
    frames(&mut rt, 2);
    assert_eq!(rt.state.nav.page, Page::Feed);
    rt.update(|app, tx| app.turn_feed(false, tx));
    frames(&mut rt, 2);
    assert!(!row(&rt) && rt.state.nav.page != Page::Feed);
}

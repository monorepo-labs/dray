use std::sync::{Arc, Mutex};

use rune::{Key, Tx};
use ui_base::store::files::{FileBody, FileState};
use ui_base::{Action, App, FileAsk, Page, Part, View as Tab, fixture, json, offscreen};

use super::*;

const CWD: &str = "/home/ada/dray";

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

fn answer(cmd: &str, args: &Value) -> Result<Value, Value> {
    let entry = |path: &str, is_dir: bool| {
        let name = path.rsplit('/').next();
        json!({ "name": name, "path": path, "isDir": is_dir, "ignored": false })
    };
    match cmd {
        "list_dir" => Ok(match args["dir"].as_str().unwrap_or("") {
            "" => json!([entry("src", true), entry("a.txt", false), entry("b.txt", false)]),
            "src" => json!([entry("src/lib", true), entry("src/main.ts", false)]),
            "src/lib" => json!([entry("src/lib/deep.ts", false)]),
            _ => json!([]),
        }),
        "read_file" => match args["path"].as_str() {
            Some(path) if path.ends_with("gone.txt") => Err(json!("No such file.")),
            path => Ok(json!({ "kind": "text", "text": format!("text of {}", path.unwrap_or("")) })),
        },
        "search_files" => Ok(json!([
            { "path": "src/lib/deep.ts", "name": "deep.ts", "dir": "src/lib" },
            { "path": "a.txt", "name": "a.txt", "dir": "" },
        ])),
        _ => Ok(Value::Null),
    }
}

fn app() -> (App, Calls) {
    let mut app = App::with_parts(&[&Files]);
    fixture::world(&mut app);
    app.nav.page = Page::Task;
    app.nav.session = Some("working".into());
    let calls = Calls::default();
    let log = calls.clone();
    let cmds = ["list_dir", "read_file", "search_files", "warm_file_index", "watch_docs"];
    app.answer_everywhere(&cmds, move |cmd, args| {
        log.lock().unwrap().push((cmd.into(), args.clone()));
        answer(cmd, args)
    });
    (app, calls)
}

fn shown() -> (App, Calls) {
    let (mut app, calls) = app();
    arrive(&mut app, "working", &mut Tx::default());
    (app, calls)
}

fn count(calls: &Calls, cmd: &str) -> usize {
    calls.lock().unwrap().iter().filter(|(c, _)| c == cmd).count()
}

fn last(calls: &Calls, cmd: &str) -> Value {
    let calls = calls.lock().unwrap();
    calls
        .iter()
        .rfind(|(c, _)| c == cmd)
        .map(|(_, a)| a.clone())
        .unwrap_or_default()
}

fn at(path: &str) -> String {
    format!("{CWD}/{path}")
}

fn press_open(app: &mut App, path: &str, line: Option<u32>) {
    let (session, path) = ("working".into(), at(path));
    app.act(Action::OpenFile { session, path, line }, &mut Tx::default());
}

fn ask(app: &mut App, path: &str, ask: FileAsk) {
    let (files, path) = ("working".into(), at(path));
    app.act(Action::File { files, path, ask }, &mut Tx::default());
}

fn rows(app: &App) -> Vec<String> {
    let view = view(app, "working").unwrap();
    view.rows.iter().map(|r| r.entry.path.clone()).collect()
}

fn active(app: &App) -> Option<&str> {
    app.store.files.of("working").active.as_deref()
}

#[test]
fn arriving_lists_the_root_and_starts_the_index() {
    let (app, calls) = shown();
    assert_eq!(rows(&app), ["src", "a.txt", "b.txt"]);
    assert_eq!(last(&calls, "warm_file_index"), json!({ "cwd": CWD }));
    assert_eq!(count(&calls, "warm_file_index"), 1);
}

#[test]
fn opening_a_file_reads_watches_and_saves_it() {
    let (mut app, calls) = shown();
    press_open(&mut app, "a.txt", None);
    assert_eq!(app.nav.view, Tab::Files);
    assert_eq!(active(&app), Some(at("a.txt").as_str()));
    let body = app
        .store
        .files
        .of("working")
        .current()
        .unwrap()
        .text()
        .unwrap()
        .to_string();
    assert_eq!(body, format!("text of {}", at("a.txt")));
    assert_eq!(
        last(&calls, "watch_docs"),
        json!({ "scope": "files", "paths": [at("a.txt")] })
    );
    let saved = app.prefs.get(OPEN).unwrap();
    assert_eq!(
        saved["working"],
        json!({ "paths": [at("a.txt")], "active": at("a.txt") })
    );
    // Again reads nothing, and moves the line.
    let reads = count(&calls, "read_file");
    press_open(&mut app, "a.txt", Some(3));
    assert_eq!(count(&calls, "read_file"), reads);
    assert_eq!(app.store.files.of("working").current().unwrap().line, Some(3));
}

#[test]
fn an_open_file_unfolds_the_tree_down_to_itself() {
    let (mut app, _) = shown();
    press_open(&mut app, "src/lib/deep.ts", None);
    assert_eq!(
        rows(&app),
        ["src", "src/lib", "src/lib/deep.ts", "src/main.ts", "a.txt", "b.txt"]
    );
    // A folder shut by hand stays shut until the file is opened afresh.
    let mut tx = Tx::default();
    tree::press_row(&mut app, "working", 0, &mut tx);
    changed(&mut app, "working", &mut tx);
    assert_eq!(rows(&app), ["src", "a.txt", "b.txt"]);
    press_open(&mut app, "src/lib/deep.ts", None);
    assert_eq!(rows(&app).len(), 6);
}

#[test]
fn a_file_from_outside_the_folder_leaves_the_tree_alone() {
    let (mut app, _) = shown();
    let (session, path) = ("working".into(), "/etc/hosts".into());
    app.act(
        Action::OpenFile {
            session,
            path,
            line: None,
        },
        &mut Tx::default(),
    );
    assert_eq!(rows(&app).len(), 3);
    assert_eq!(active(&app), Some("/etc/hosts"));
}

#[test]
fn closing_saves_and_says_which_tab_went() {
    let (mut app, calls) = shown();
    press_open(&mut app, "a.txt", None);
    press_open(&mut app, "b.txt", None);
    ask(&mut app, "b.txt", FileAsk::Close);
    assert_eq!(active(&app), Some(at("a.txt").as_str()));
    assert_eq!(last(&calls, "watch_docs")["paths"], json!([at("a.txt")]));
    ask(&mut app, "b.txt", FileAsk::Reopen);
    assert_eq!(app.store.files.of("working").open.len(), 2);
    assert_eq!(active(&app), Some(at("a.txt").as_str()));
    ask(&mut app, "b.txt", FileAsk::Activate);
    assert_eq!(active(&app), Some(at("b.txt").as_str()));
    ask(&mut app, "a.txt", FileAsk::Close);
    ask(&mut app, "b.txt", FileAsk::Close);
    assert_eq!(app.prefs.get(OPEN), Some(&json!({})));
}

#[test]
fn a_file_that_will_not_read_says_why() {
    let (mut app, _) = shown();
    press_open(&mut app, "gone.txt", None);
    let state = &app.store.files.of("working").current().unwrap().state;
    assert_eq!(*state, FileState::Error("No such file.".into()));
}

#[test]
fn a_change_on_disk_reads_the_open_file_again() {
    let (mut app, calls) = shown();
    press_open(&mut app, "a.txt", None);
    let reads = count(&calls, "read_file");
    Files.event("doc_changed", &json!(at("a.txt")), &mut app, &mut Tx::default());
    assert_eq!(count(&calls, "read_file"), reads + 1);
    Files.event("doc_changed", &json!(at("b.txt")), &mut app, &mut Tx::default());
    assert_eq!(count(&calls, "read_file"), reads + 1);
}

#[test]
fn a_turns_end_lists_and_reads_again() {
    let (mut app, calls) = shown();
    press_open(&mut app, "a.txt", None);
    let before = (count(&calls, "list_dir"), count(&calls, "read_file"));
    let mut tx = Tx::default();
    Files.event("agent_event", &Value::Null, &mut app, &mut tx);
    assert_eq!((count(&calls, "list_dir"), count(&calls, "read_file")), before);
    let ended = json!({ "sessionId": "working", "status": "completed", "modified": null });
    app.store.event("session_status", &ended);
    Files.event("session_status", &ended, &mut app, &mut tx);
    assert_eq!(
        (count(&calls, "list_dir"), count(&calls, "read_file")),
        (before.0 + 1, before.1 + 1)
    );
}

#[test]
fn a_deleted_session_takes_its_files_with_it() {
    let (mut app, _) = shown();
    press_open(&mut app, "a.txt", None);
    Files.event("session_deleted", &json!("working"), &mut app, &mut Tx::default());
    assert!(app.store.files.of("working").open.is_empty());
    assert_eq!(app.prefs.get(OPEN), Some(&json!({})));
}

#[test]
fn saved_files_come_back_and_are_read_on_arrival() {
    let (mut app, calls) = app();
    let saved = json!({ "working": { "paths": [at("a.txt"), at("b.txt")], "active": at("b.txt") } });
    app.prefs.set(OPEN, saved);
    Files.init(&mut app);
    assert_eq!(count(&calls, "read_file"), 0);
    arrive(&mut app, "working", &mut Tx::default());
    assert_eq!(count(&calls, "read_file"), 2);
    let file = app.store.files.of("working").current().unwrap();
    assert!(matches!(file.state, FileState::Ready(FileBody::Text { .. })));
}

#[test]
fn the_filter_searches_picks_and_clears() {
    let (mut app, calls) = shown();
    let mut tx = Tx::default();
    list::type_in(&mut app, "working", "de");
    assert_eq!(
        last(&calls, "search_files"),
        json!({ "cwd": CWD, "query": "de", "limit": 25 })
    );
    let hit = |app: &App| view(app, "working").unwrap().hit;
    for (key, to) in [(Key::Down, 1), (Key::Down, 1), (Key::Up, 0), (Key::Up, 0)] {
        assert!(list::press(&mut app, "working", key, &mut tx));
        assert_eq!(hit(&app), to);
    }
    assert!(list::press(&mut app, "working", Key::Enter, &mut tx));
    assert_eq!(active(&app), Some(at("src/lib/deep.ts").as_str()));
    let it = view(&app, "working").unwrap();
    assert!(it.query.text.is_empty() && it.matches.is_empty());
    // Escape clears without picking.
    list::type_in(&mut app, "working", "a");
    assert!(list::press(&mut app, "working", Key::Escape, &mut tx));
    assert!(view(&app, "working").unwrap().query.text.is_empty());
    assert_eq!(app.store.files.of("working").open.len(), 1);
}

#[test]
fn the_keyboard_walks_the_tree() {
    let (mut app, _) = shown();
    let mut tx = Tx::default();
    let mut key = |app: &mut App, key: Key| {
        tree::press(app, "working", key, &mut tx);
        view(app, "working").unwrap().cursor.clone().unwrap_or_default()
    };
    assert_eq!(key(&mut app, Key::Down), "src");
    assert_eq!(key(&mut app, Key::Right), "src");
    assert_eq!(rows(&app), ["src", "src/lib", "src/main.ts", "a.txt", "b.txt"]);
    assert_eq!(key(&mut app, Key::Right), "src/lib");
    assert_eq!(key(&mut app, Key::Down), "src/main.ts");
    assert_eq!(key(&mut app, Key::Left), "src");
    key(&mut app, Key::Left);
    assert_eq!(rows(&app).len(), 3);
    assert_eq!(key(&mut app, Key::Down), "a.txt");
    key(&mut app, Key::Enter);
    assert_eq!(active(&app), Some(at("a.txt").as_str()));
}

#[test]
fn a_video_that_will_not_play_says_why_until_it_is_read_again() {
    let (mut app, _) = shown();
    let path = at("clip.mp4");
    let ok = json!({ "kind": "video", "path": path });
    app.answer_with(&["read_file", "watch_docs", "list_dir"], move |_, _| Ok(ok.clone()));
    press_open(&mut app, "clip.mp4", None);
    let why = |app: &App| viewer::video_failure(app, "working", &at("clip.mp4"));
    assert_eq!(why(&app), None);
    viewer::fail_video(&mut app, "working", &path);
    assert_eq!(why(&app).as_deref(), Some("This video's format can't be played here."));
    super::read(&mut app, "working", &path);
    assert_eq!(why(&app), None);
    app.answer_with(&["read_file"], |_, _| Err(json!("No such file.")));
    viewer::fail_video(&mut app, "working", &path);
    assert_eq!(why(&app).as_deref(), Some("No such file."));
}

#[test]
fn a_video_no_player_shows_is_refused_though_its_own_has_not_failed() {
    let (mut app, _) = shown();
    let path = at("clip.mp4");
    let ok = json!({ "kind": "video", "path": path });
    app.answer_with(&["read_file", "watch_docs", "list_dir"], move |_, _| Ok(ok.clone()));
    press_open(&mut app, "clip.mp4", None);
    let was = ui_pictures::Clip::Source(path.as_str().into()).player();
    assert!(!matches!(was.state(), rune::PlayerState::Failed(_)));
    viewer::heard(&mut app, "working", &path, &was, None);
    let why = viewer::video_failure(&app, "working", &path);
    assert_eq!(why.as_deref(), Some("This video's format can't be played here."));
}

#[test]
fn another_task_starts_the_view_over_and_stops_its_video() {
    let (mut app, _) = app();
    let clip = json!({ "kind": "video", "path": at("clip.mp4") });
    app.answer_with(&["read_file", "watch_docs", "list_dir"], move |_, _| Ok(clip.clone()));
    arrive(&mut app, "working", &mut Tx::default());
    press_open(&mut app, "clip.mp4", None);
    list::type_in(&mut app, "working", "clip");
    let held = |app: &App| {
        let made = viewer::holds(app, "working", &at("clip.mp4"));
        assert_eq!(view(app, "working").is_some(), made);
        made
    };
    // Only looking at the chat keeps both.
    leave(&mut app, "working");
    app.act(Action::Open("working".into()), &mut Tx::default());
    assert!(held(&app));
    app.act(Action::Open("asking".into()), &mut Tx::default());
    assert!(!held(&app));
    assert_eq!(app.store.files.of("working").open.len(), 1);
}

#[test]
fn a_list_brought_back_is_unfolded_to_the_open_file_alone() {
    let (mut app, calls) = shown();
    let mut tx = Tx::default();
    press_open(&mut app, "a.txt", None);
    tree::press_row(&mut app, "working", 0, &mut tx);
    list::type_in(&mut app, "working", "de");
    assert_eq!(rows(&app).len(), 5);
    list::show(&mut app, "working", false, &mut tx);
    // Hidden, there is no tree to list for.
    let lists = count(&calls, "list_dir");
    tree::relist(&mut app, "working");
    press_open(&mut app, "src/lib/deep.ts", None);
    assert_eq!(count(&calls, "list_dir"), lists);
    ask(&mut app, "a.txt", FileAsk::Activate);
    list::show(&mut app, "working", true, &mut tx);
    assert_eq!(rows(&app), ["src", "a.txt", "b.txt"]);
    let it = view(&app, "working").unwrap();
    assert_eq!(it.cursor.as_deref(), Some("a.txt"));
    assert_eq!(it.query.text, "de");
}

#[test]
fn a_folder_link_opens_the_folder_without_its_slash() {
    let (mut app, _) = shown();
    press_open(&mut app, "src/", None);
    assert_eq!(active(&app), Some(at("src").as_str()));
}

#[test]
fn an_arrow_held_with_a_modifier_moves_in_the_tree_and_goes_on() {
    let (mut app, _) = shown();
    let mut chord = KeyEvent {
        key: Key::Right,
        mods: Default::default(),
    };
    tree::press(&mut app, "working", Key::Down, &mut Tx::default());
    chord.mods.cmd = true;
    assert!(!tree::pressed(&mut app, "working", &chord, &mut Tx::default()));
    assert_eq!(rows(&app).len(), 5);
    chord.key = Key::Enter;
    assert!(!tree::pressed(&mut app, "working", &chord, &mut Tx::default()));
    assert_eq!(rows(&app).len(), 5);
}

#[test]
fn a_list_comes_back_where_it_was() {
    let (mut app, _) = app();
    app.nav.view = Tab::Files;
    app.stage((800.0, 90.0), |app| match app.nav.page {
        Page::Task => app.draw(Place::View(Tab::Files, "working")).expect("the view"),
        _ => col(),
    });
    let mut window = offscreen(app);
    let list = tree::tree_key("working");
    for _ in 0..5 {
        window.frame(0.02);
    }
    window.update(|_, tx| tx.scroll_to_instant(tree::tree_key("working"), 0.0, 20.0));
    window.frame(0.02);
    assert_eq!(window.scroll_offset_f64(&list), Some((0.0, 20.0)));
    for page in [Page::Issues, Page::Task] {
        window.update(move |app, _| app.nav.page = page);
        for _ in 0..5 {
            window.frame(0.02);
        }
    }
    assert_eq!(window.scroll_offset_f64(&list), Some((0.0, 20.0)));
}

#[test]
fn a_file_in_a_card_is_read_and_watched_with_no_view_of_its_own() {
    let (mut app, calls) = app();
    let frame = |app: &mut App| Files.frame(0.0, app, &mut Tx::default());
    app.store.files.open("working", &at("a.txt"), None);
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    let key = format!("file:{}", at("a.txt"));
    panes.add("working", "chat", &key, ui_splits::panes::Side::Right);
    assert!(frame(&mut app) && !frame(&mut app));
    let watched = |paths: &[String]| json!({ "scope": format!("filepane:{}", at("a.txt")), "paths": paths });
    assert_eq!(last(&calls, "watch_docs"), watched(&[at("a.txt")]));

    let reads = count(&calls, "read_file");
    Files.event("doc_changed", &json!(at("a.txt")), &mut app, &mut Tx::default());
    assert_eq!(count(&calls, "read_file"), reads + 1);
    // A change may have been missed. Its watch is the machines' to arm again.
    Files.connected(&mut app);
    assert_eq!(
        (count(&calls, "read_file"), count(&calls, "watch_docs")),
        (reads + 2, 1)
    );

    assert!(viewer::holds(&app, "working", &at("a.txt")));
    app.part_mut::<ui_splits::Splits>().panes.remove("working", &key);
    frame(&mut app);
    assert_eq!(last(&calls, "watch_docs"), watched(&[]));
    // Nothing draws it now, and a video would have played on.
    assert!(!viewer::holds(&app, "working", &at("a.txt")));
}

#[test]
fn two_picks_in_cards_each_keep_their_view_and_their_watch() {
    let (mut app, calls) = app();
    let (one, two) = ("pick:1:working", "pick:2:working");
    let mut tx = Tx::default();
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    for key in ["pick:1", "pick:2"] {
        panes.add("working", "chat", key, ui_splits::panes::Side::Right);
    }
    panes.light("working", Some("chat".into()));
    app.store.files.open(one, &at("a.txt"), None);
    app.store.files.open(two, &at("b.txt"), None);
    arrive(&mut app, one, &mut tx);
    arrive(&mut app, two, &mut tx);
    assert!(view(&app, one).is_some() && view(&app, two).is_some());
    let armed = |app: &App, scope: &str| state(app).watched[scope].clone();
    assert_eq!(armed(&app, "pick:1"), [at("a.txt")]);
    assert_eq!(armed(&app, "pick:2"), [at("b.txt")]);

    let light = |app: &mut App, lead: Option<String>| {
        app.part_mut::<ui_splits::Splits>().panes.light("working", lead);
        Files.frame(0.0, app, &mut Tx::default())
    };
    let reads = count(&calls, "read_file");
    assert!(light(&mut app, None) && on_screen(&app).is_empty());
    // Its row left and come back to, with another tab lit.
    leave(&mut app, one);
    arrive(&mut app, one, &mut tx);
    assert!(on_screen(&app).is_empty());
    assert!(!light(&mut app, None));
    assert_eq!(count(&calls, "read_file"), reads);
    assert!(light(&mut app, Some("chat".into())));
    assert_eq!((on_screen(&app).len(), count(&calls, "read_file")), (2, reads + 2));

    app.part_mut::<ui_splits::Splits>().panes.remove("working", "pick:1");
    leave(&mut app, one);
    assert!(armed(&app, "pick:1").is_empty());
    assert_eq!(armed(&app, "pick:2"), [at("b.txt")]);
}

#[test]
fn a_bots_lit_pick_is_the_files_on_screen_off_its_own_tasks_folder() {
    let (mut app, _) = shown();
    let here = |app: &App| app.files_shown();
    assert_eq!(here(&app), None, "on the chat");
    app.nav.view = Tab::Files;
    assert_eq!(here(&app), Some(("working".into(), CWD.into())));
    app.nav.session = Some("bot-chat".into());
    app.nav.view = Tab::Pick;
    assert_eq!(here(&app), None, "a Diff pick, or none yet");
    let pick = "pick:1:working";
    arrive(&mut app, pick, &mut Tx::default());
    assert_eq!(here(&app), Some((pick.into(), CWD.into())));
    leave(&mut app, pick);
    assert_eq!(here(&app), None);
}

/// Not as React's, which opens it over the task.
#[test]
fn a_link_in_a_bots_task_opens_a_tab_in_the_bots_row_on_any_machine() {
    let machines = ["/home/ada/out/run.mp4", "dray://mini/home/ada/out/run.mp4"];
    for (clip, card) in machines.into_iter().flat_map(|clip| [(clip, false), (clip, true)]) {
        let (mut app, _) = app();
        // The task lit in the bot's row, or in a card beside the bot's chat.
        let step_in = |app: &mut App| {
            app.nav.view = Tab::Chat;
            app.nav.session = Some(if card { "bot-chat" } else { "working" }.into());
            app.nav.row = (!card).then(|| "bot-chat".into());
        };
        if card {
            let splits = app.part_mut::<ui_splits::Splits>();
            splits
                .panes
                .add("bot-chat", "chat", "task:working", ui_splits::panes::Side::Right);
        }
        let press = |app: &mut App, path: &str| {
            step_in(app);
            let (session, path, line) = ("working".into(), path.into(), None);
            app.act(Action::OpenFile { session, path, line }, &mut Tx::default());
            assert_eq!(app.nav.session.as_deref(), Some("bot-chat"), "{clip} {card}");
            assert_eq!(app.nav.view, Tab::Files, "{clip} {card}");
        };
        press(&mut app, clip);
        press(&mut app, "/home/ada/out/notes.txt");
        press(&mut app, clip);
        let files = app.store.files.of("bot-chat");
        let open: Vec<_> = files.open.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(open, [clip, "/home/ada/out/notes.txt"], "one tab each");
        assert_eq!(files.active.as_deref(), Some(clip), "the open one in front");
        assert!(app.store.files.of("working").open.is_empty());
    }
}

#[test]
fn a_file_picked_in_a_bots_tasks_own_files_view_stays_in_it() {
    let (mut app, _) = shown();
    app.nav.row = Some("bot-chat".into());
    app.nav.view = Tab::Files;
    press_open(&mut app, "a.txt", None);
    assert_eq!(app.nav.session.as_deref(), Some("working"));
    assert_eq!(active(&app), Some(at("a.txt").as_str()));
}

#[test]
fn a_file_from_another_machine_is_read_again_as_that_machine_comes_back() {
    let (mut app, calls) = shown();
    let far = "dray://mini/home/ada/out/notes.txt";
    press_open(&mut app, "a.txt", None);
    let (session, path, line) = ("working".into(), far.into(), None);
    app.act(Action::OpenFile { session, path, line }, &mut Tx::default());
    let reads = count(&calls, "read_file");
    back(&mut app, "mini");
    assert_eq!(count(&calls, "read_file"), reads + 1, "its own file alone");
    assert_eq!(last(&calls, "read_file"), json!({ "path": "/home/ada/out/notes.txt" }));
}

/// A listing's entry, say: its card is keyed on the bot's row, whichever task is lit.
#[test]
fn a_link_in_a_files_card_beside_a_lit_task_opens_in_the_bots_row() {
    let (mut app, _) = app();
    app.nav.session = Some("working".into());
    app.nav.row = Some("bot-chat".into());
    app.nav.view = Tab::Chat;
    let (session, path, line) = ("bot-chat".into(), "/home/ada/out/notes.txt".into(), None);
    app.act(Action::OpenFile { session, path, line }, &mut Tx::default());
    assert_eq!(app.nav.session.as_deref(), Some("bot-chat"), "not the task's own Files");
    assert_eq!(app.nav.view, Tab::Files);
    assert_eq!(
        app.store.files.of("bot-chat").active.as_deref(),
        Some("/home/ada/out/notes.txt")
    );
}

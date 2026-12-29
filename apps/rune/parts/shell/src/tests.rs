use std::cell::Cell;

use rune::{Key, KeyEvent, Mods, Runtime, ScrollSpec, TextEdit, Tx, text_input};
use ui_base::{Action, fixture, offscreen, type_};

use super::*;

/// The world on a 1200px window, after one frame.
fn app() -> App {
    let mut app = App::with_parts(&[&Shell]);
    fixture::world(&mut app);
    resize(&mut app, 1200.0);
    app
}

fn resize(app: &mut App, width: f32) {
    let mut facts = app.window.get();
    facts.size = (width, 800.0);
    facts.reduced_motion = true;
    app.window.set(facts);
    size_panes(app, 0.0, &mut Tx::default());
}

fn width(app: &App) -> f32 {
    app.panes.panel.shown()
}

#[test]
fn the_panels_width_is_its_sessions_own() {
    let mut app = app();
    app.prefs.set("ade.rightPanelWidth.idle", 400.0);
    app.nav.panel = Some(Default::default());
    app.open("done");
    resize(&mut app, 1200.0);
    assert_eq!(width(&app), 512.0);
    app.open("idle");
    resize(&mut app, 1200.0);
    assert_eq!(width(&app), 400.0);
}

#[test]
fn the_sidebar_outranks_the_panel_and_the_chat_keeps_its_floor() {
    let mut app = app();
    app.open("idle");
    app.nav.panel = Some(Default::default());
    resize(&mut app, 1000.0);
    assert_eq!((app.sidebar_width(), width(&app)), (Some(240.0), 400.0));
    // The width asked for comes back with the room.
    resize(&mut app, 1200.0);
    assert_eq!(width(&app), 512.0);
    // A shut sidebar holds nothing.
    app.prefs.set("ade.sidebarCollapsed", true);
    resize(&mut app, 1000.0);
    assert_eq!(width(&app), 512.0);
}

#[test]
fn the_panel_drags_from_the_edge_facing_the_chat() {
    let mut app = app();
    assert_eq!(app.panes.panel.edge, Edge::Left);
    app.prefs.set("ade.panelSide", "left");
    resize(&mut app, 1200.0);
    assert_eq!(app.panes.panel.edge, Edge::Right);
}

#[test]
fn the_tab_row_starts_at_the_sheet_or_after_the_toggle() {
    let app = app();
    let lead = titlebar::lead(&app);
    assert_eq!(titlebar::row_start(&app, Some(240.0)), 240.0);
    assert_eq!(titlebar::row_start(&app, None), lead);
}

thread_local! {
    static PANELS: Cell<usize> = const { Cell::new(0) };
    static FLOATS: Cell<usize> = const { Cell::new(0) };
}

struct Search(TextEdit);

impl Default for Search {
    fn default() -> Search {
        Search(TextEdit::new("a word"))
    }
}

/// The other parts, as lists long enough to scroll.
struct Rest;

impl Part for Rest {
    fn id(&self) -> &'static str {
        "rest"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<Search>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let key = match place {
            Place::Page(Page::NewTask) => return Some(el().key("new-task").w_full().h(120.0)),
            Place::Page(page) => format!("{page:?}"),
            Place::View(view, id) => {
                if view == View::Changes {
                    FLOATS.set(FLOATS.get() + 1);
                    app.float(|layer| layer.push(el().key("floated").size(10.0, 10.0)));
                }
                format!("{view:?} {id}")
            }
            Place::Composer(id) => return Some(el().key(format!("composer {id:?}")).w_full().h(100.0)),
            // The way back to a parent lies over the sidebar, as `tabs` has it.
            Place::Titlebar if app.store.session("idle")?.hidden => {
                let back = el().key("crumb").size(60.0, 28.0).ml(-150.0);
                return Some(back.on_press(|app: &mut App| app.unfolded = true));
            }
            Place::Titlebar => return app.draw(Place::Branch(app.nav.session.as_deref()?)),
            Place::PagePanel(Page::Issues) => {
                PANELS.set(PANELS.get() + 1);
                return Some(el().key("issue").w_full().h(40.0));
            }
            Place::Sidebar => {
                // A field: it takes the arrows, as the sidebar's search does.
                let field = text_input(&app.part::<Search>().unwrap().0, type_::UI);
                let field = field
                    .key("search")
                    .h(24.0)
                    .on_edit(|app: &mut App| &mut app.part_mut::<Search>().0);
                // Something only the rail shows, which fades as the sidebar turns into it.
                let foot = el().key("rail/foot").size(24.0, 24.0).fill(app.look().c.foreground);
                let foot = foot.animated_changes().opacity(if app.rail() { 1.0 } else { 0.0 });
                let foot = foot.opacity_motion(rune::Curve::ease_in_out(0.15));
                return Some(col().w_full().instant_changes().child(field).child(foot));
            }
            _ => return None,
        };
        let rows = (0..100).map(|i| el().key(format!("row/{i}")).h(40.0));
        let list = col().key(key).w_full().h_full().min_h(0.0);
        Some(list.scroll(ScrollSpec::default()).children(rows))
    }
}

/// The whole window at rest, polled as the real one is.
fn window() -> Runtime<App> {
    let mut app = App::with_parts(&[&Shell, &Rest]);
    fixture::world(&mut app);
    app.answer_with(&["get_session_by_id"], |_, _| Err(ui_base::json!("offline")));
    app.answers(&[("mark_session_read", ui_base::json!(null))]);
    app.open("idle");
    let mut rt = offscreen(app);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn act(rt: &mut Runtime<App>, action: Action) {
    rt.update(|app, tx| app.act(action, tx));
    settle(rt);
}

/// Whether the element with this key has any room on screen.
fn shown(rt: &Runtime<App>, key: &str) -> bool {
    let all = rt.elements();
    all.iter().any(|e| e.key.as_deref() == Some(key) && e.rect[3] > 0.0)
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let all = rt.elements();
    let [x, y, w, h] = all.iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn scrolled(rt: &Runtime<App>, key: &str) -> f64 {
    rt.scroll_offset_f64(key).map_or(0.0, |(_, y)| y)
}

#[test]
fn a_view_keeps_its_place_while_another_is_up() {
    let mut rt = window();
    act(&mut rt, Action::Show(View::Changes));
    rt.wheel(600.0, 400.0, -300.0);
    settle(&mut rt);
    let at = scrolled(&rt, "Changes idle");
    assert_ne!(at, 0.0, "it scrolled");
    let away = [
        Action::Show(View::Chat),
        Action::Go(Page::Issues),
        Action::OpenSettings("servers"),
    ];
    for action in away {
        let name = format!("{action:?}");
        act(&mut rt, action);
        rt.update(|app, _| (app.nav.page, app.nav.view, app.nav.settings) = (Page::Task, View::Changes, None));
        settle(&mut rt);
        assert_eq!(scrolled(&rt, "Changes idle"), at, "{name}");
    }
}

#[test]
fn a_view_off_screen_floats_nothing() {
    let floats = |rt: &mut Runtime<App>| {
        FLOATS.set(0);
        rt.update(|app, _| app.now += 1);
        rt.frame(1.0 / 60.0);
        shown(rt, "floated")
    };
    let mut rt = window();
    act(&mut rt, Action::Show(View::Changes));
    assert!(floats(&mut rt));
    act(&mut rt, Action::Show(View::Chat));
    assert!(!floats(&mut rt));
    assert_eq!(FLOATS.get(), 1, "though it is still drawn");
}

#[test]
fn another_task_starts_with_none_of_the_last_ones_views() {
    let mut rt = window();
    act(&mut rt, Action::Show(View::Changes));
    act(&mut rt, Action::Open("done".into()));
    assert_eq!(rt.state.part::<State>().unwrap().views, [View::Chat]);
}

#[test]
fn a_closed_runs_view_is_let_go() {
    let mut app = app();
    app.open("idle");
    app.part_mut::<State>().views = vec![View::Chat, View::Run];
    app.part_mut::<State>().row = "idle".into();
    remember(&mut app);
    assert_eq!(app.part::<State>().unwrap().views, [View::Chat]);
}

#[test]
fn what_reads_on_mounting_goes_when_it_is_left() {
    let mut rt = window();
    act(&mut rt, Action::Show(View::Files));
    act(&mut rt, Action::Go(Page::Pulls));
    act(&mut rt, Action::Show(View::Chat));
    let drawn = |rt: &Runtime<App>, key: &str| rt.elements().iter().any(|e| e.key.as_deref() == Some(key));
    act(&mut rt, Action::Open("idle".into()));
    assert!(!drawn(&rt, "Files idle") && !drawn(&rt, "Pulls"));
}

#[test]
fn a_page_left_never_fades_over_the_next() {
    let mut rt = window();
    act(&mut rt, Action::Go(Page::NewTask));
    rt.update(|app, tx| app.act(Action::Open("idle".into()), tx));
    for _ in 0..2 {
        rt.frame(1.0 / 60.0);
    }
    let left = rt.elements().into_iter().any(|e| e.key.as_deref() == Some("new-task"));
    assert!(!left);
}

#[test]
fn the_new_task_has_a_view_of_its_own() {
    let mut rt = window();
    act(&mut rt, Action::Show(View::Files));
    act(&mut rt, Action::Go(Page::NewTask));
    assert!(shown(&rt, "new-task"), "its composer, not Files");
    act(&mut rt, Action::Show(View::Browser));
    assert!(!shown(&rt, "new-task"));
    assert!(shown(&rt, "Browser new-task"));
    // It stays lit there, and only there.
    act(&mut rt, Action::Open("idle".into()));
    assert_ne!(rt.state.nav.view, View::Browser);
    act(&mut rt, Action::Go(Page::NewTask));
    assert!(shown(&rt, "Browser new-task"));
    rt.wheel(600.0, 400.0, -300.0);
    settle(&mut rt);
    let at = scrolled(&rt, "Browser new-task");
    assert_ne!(at, 0.0);
    act(&mut rt, Action::Show(View::Chat));
    assert!(shown(&rt, "new-task"));
    act(&mut rt, Action::Show(View::Browser));
    assert_eq!(scrolled(&rt, "Browser new-task"), at);
}

#[test]
fn a_pages_panel_is_drawn_once_a_frame() {
    let mut rt = window();
    act(&mut rt, Action::Go(Page::Issues));
    assert!(shown(&rt, "issue"));
    let drawn = |rt: &mut Runtime<App>| {
        PANELS.set(0);
        rt.update(|app, _| app.now += 1);
        rt.frame(1.0 / 60.0);
        PANELS.get()
    };
    assert_eq!(drawn(&mut rt), 1);
    // The panel is on screen, so its edge answers to the sidebar's.
    assert_eq!(width(&rt.state), 512.0);
}

#[test]
fn a_press_on_an_edge_leaves_the_keyboard_where_it_was() {
    let mut rt = window();
    let focused = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    rt.update(|_, tx| tx.focus("search", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("search"));
    let edge = rt.state.sidebar_width().unwrap();
    rt.pointer_move(edge, 400.0);
    rt.pointer_down(edge, 400.0);
    rt.pointer_move(edge + 90.0, 400.0);
    settle(&mut rt);
    rt.pointer_up(edge + 90.0, 400.0);
    settle(&mut rt);
    assert_eq!(rt.state.sidebar_width(), Some(edge + 90.0), "it dragged");
    assert_eq!(focused(&rt).as_deref(), Some("search"));
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.sidebar_width(), Some(edge + 90.0), "an arrow is the field's");
}

#[test]
fn an_open_search_opens_the_rail_out() {
    let mut rt = window();
    rt.update(|app, _| {
        app.prefs.set(SIDEBAR_WIDTH, 56.0);
        app.panes = ui_base::Panes::default();
    });
    settle(&mut rt);
    assert!(rt.state.rail());
    for (on, width) in [(true, 240.0), (false, 56.0)] {
        rt.update(|app, _| app.unfolded = on);
        settle(&mut rt);
        assert_eq!(rt.state.sidebar_width(), Some(width));
    }
}

/// The panel's width on each of the first frames after `to`.
fn frames(rt: &mut Runtime<App>, to: Page) -> Vec<f32> {
    rt.update(|app, _| app.nav.page = to);
    (0..4)
        .map(|_| {
            rt.frame(1.0 / 60.0);
            width(&rt.state)
        })
        .collect()
}

#[test]
fn a_task_come_back_to_has_its_own_panel_width_at_once() {
    let mut rt = window();
    rt.update(|app, _| {
        app.prefs.set("ade.rightPanelWidth.done", 460.0);
        app.nav.panel = Some(Default::default());
    });
    act(&mut rt, Action::Open("done".into()));
    assert_eq!(frames(&mut rt, Page::Task), [460.0; 4]);
    for away in [Page::Settings, Page::NewBot, Page::NewTask] {
        frames(&mut rt, away);
        assert_eq!(frames(&mut rt, Page::Task), [460.0; 4], "from {away:?}");
    }
    // The issues page keeps a panel of its own, whose width ends with it.
    frames(&mut rt, Page::Issues);
    assert_eq!(frames(&mut rt, Page::Task), [460.0; 4]);
}

#[test]
fn settings_lies_over_the_page_it_opened_on() {
    let mut rt = window();
    act(&mut rt, Action::OpenSettings("servers"));
    assert_eq!((rt.state.nav.main(), task(&rt.state)), (Page::Task, Some("idle")));
    act(&mut rt, Action::Go(Page::Settings));
    assert_eq!((rt.state.nav.main(), task(&rt.state)), (Page::Task, Some("idle")));
}

#[test]
fn the_gear_makes_way_for_the_way_back_to_a_parent() {
    let mut rt = window();
    assert!(shown(&rt, "settings"));
    rt.update(|app, _| {
        let idle = app.store.sessions.iter_mut().find(|i| i.session_id == "idle").unwrap();
        (idle.hidden, idle.parent_session_id) = (true, Some("done".into()));
    });
    settle(&mut rt);
    assert!(!shown(&rt, "settings"));
    press(&mut rt, "crumb");
    assert!(rt.state.unfolded, "nothing of the header's lies over it");
    // In its bot's own row it needs no way back.
    rt.update(|app, _| app.nav.row = Some("done".into()));
    settle(&mut rt);
    assert!(shown(&rt, "settings"));
}

#[test]
fn a_branch_on_another_machine_copies_the_path_alone() {
    let mut rt = window();
    rt.update(|app, _| {
        let idle = app.store.sessions.iter_mut().find(|i| i.session_id == "idle").unwrap();
        (idle.cwd, idle.branch) = ("dray://box/srv/app".into(), Some("main".into()));
    });
    settle(&mut rt);
    press(&mut rt, "branch");
    let copied = rt.take_copy_request().expect("a press copies");
    assert_eq!(&*copied, "/srv/app");
    let id = copied.id().expect("it says when it landed");
    let check = |rt: &Runtime<App>| rt.state.part::<branch::State>().unwrap().0.get().is_some();
    rt.complete_copy(id, Ok(()));
    rt.frame(0.0);
    assert!(check(&rt));
    for _ in 0..2 {
        settle(&mut rt);
    }
    assert!(!check(&rt), "1.6 seconds later");
}

#[test]
fn the_sidebar_is_the_rail_only_once_it_has_landed() {
    let mut rt = window();
    let mut fold = |width: f32| -> Vec<bool> {
        rt.update(|app, _| {
            app.panes
                .sidebar
                .step(if width < 100.0 { &Key::Left } else { &Key::Right });
        });
        let mut rail = Vec::new();
        while rail.is_empty() || rt.state.folding().is_some() {
            rt.frame(1.0 / 60.0);
            rail.push(rt.state.rail());
            assert_eq!(rail.last(), Some(&(rt.state.folding().is_none() && width < 100.0)));
        }
        assert_eq!(rt.state.sidebar_width(), Some(width));
        rail
    };
    // Folding keeps its rows until the end, and opening has them from the start.
    assert_eq!(fold(56.0).iter().filter(|rail| **rail).count(), 1);
    assert!(fold(240.0).len() > 4);
}

#[test]
fn what_only_the_rail_has_comes_and_goes_on_its_own_motion() {
    let mut rt = window();
    for key in [Key::Left, Key::Right] {
        rt.update(|app, _| {
            app.panes.sidebar.step(&key);
        });
        let mut drawn = Vec::new();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            let all = rt.elements();
            let foot = all.iter().find(|e| e.key.as_deref() == Some("rail/foot"));
            drawn.push(foot.expect("drawn").opacity);
        }
        let part = drawn.iter().filter(|o| **o > 0.0 && **o < 1.0).count();
        assert!(part > 3, "{key:?}: {drawn:?}");
        assert_eq!(drawn.last(), Some(&if rt.state.rail() { 1.0 } else { 0.0 }));
    }
}

//! `./snap splits`. The tab row and the sidebar are stand-ins: a part draws only itself.

use rune::{El, Tx, col, el, icon, row, text};
use ui_base::icons::{hero, lucide};
use ui_base::store::fixture::event_json;
use ui_base::store::split::{EMPTY_VIEW, GROUPS_KEY, Region};
use ui_base::{Action, App, Page, Part, Place, Typing, Value, View, fade, fixture, json, snapshot, stand_in, type_};
use ui_splits::panes::{Head, Hint, Side};
use ui_splits::session::{Held, Target};

struct Rest;

impl Part for Rest {
    fn id(&self) -> &'static str {
        "rest"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let look = app.look();
        let name = match place {
            Place::Sidebar => "The sidebar",
            Place::Composer(_) => {
                let box_ = el().w_full().max_w(768.0).h(96.0).radius(14.0).fill(look.c.composer);
                let box_ = box_.border(1.0, look.c.border);
                return Some(col().w_full().items_center().px(16.0).pb(12.0).pt(4.0).child(box_));
            }
            Place::Page(Page::NewTask) => "The new task",
            Place::WebPane(..) => "A page",
            Place::View(View::Changes, _) => "The Diff view",
            Place::TabBody(_, key) if key.starts_with("pick:") => "A bot's pick",
            Place::TabBody(..) => return Some(code(app)),
            _ => return None,
        };
        Some(stand_in(look, name))
    }
}

fn code(app: &App) -> El {
    let c = &app.look().c;
    let lines = ["export function drop() {", "  return hint?.label ?? null;", "}"];
    col()
        .w_full()
        .padding(12.0)
        .children(lines.map(|l| text(l).font(type_::CODE).color(c.foreground)))
}

/// A short chat for whichever task asks.
fn chats(app: &mut App) {
    let sessions = app.store.sessions.clone();
    let asked = ["get_session_by_id", "mark_session_read", "refresh_session"];
    app.answer_with(&asked, move |cmd, args| {
        if cmd != "get_session_by_id" {
            return Ok(Value::Null);
        }
        let id = args["sessionId"].as_str().or(args["id"].as_str()).unwrap_or_default();
        let item = sessions.iter().find(|i| i.session_id == id);
        let mut item = serde_json::to_value(item).map_err(|e| json!(e.to_string()))?;
        let said = [
            json!({ "type": "user_message", "text": "What is left on this one?" }),
            json!({ "type": "assistant_text", "text": "The list holds its place now. Two things are left:\n\n1. A test for a pull request that merges mid-scroll.\n2. The same fix on the phone, which draws its own list.\n\nI would do the test first: it is what says the second one is right." }),
            json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn", "finalText": null, "usage": null, "durationMs": 42000 }),
        ];
        let events = said.into_iter().enumerate();
        let events: Vec<Value> = events
            .map(|(i, p)| event_json(id, &format!("{id}-{i}"), i as u64, p))
            .collect();
        item["events"] = json!(events);
        item["olderBefore"] = Value::Null;
        Ok(item)
    });
}

fn setup(app: &mut App) {
    app.use_parts(&[
        &part_shell::Shell,
        &part_splits::Splits,
        &part_transcript::Transcript,
        &Rest,
    ]);
    fixture::world(app);
    for item in &mut app.store.sessions {
        match item.session_id.as_str() {
            "idle" => item.branch = Some("worktree-ivory-plum-glacier".into()),
            "done" => item.branch = Some("fix/login".into()),
            _ => {}
        }
    }
    chats(app);
    app.stage((1200.0, 800.0), |app| app.draw(Place::Frame).unwrap_or_else(rune::el));
}

fn grid(app: &mut App, columns: Value) {
    setup(app);
    let group = json!([{ "id": 1, "columns": columns, "space": null }]);
    app.prefs.set(GROUPS_KEY, group);
    app.open("idle");
}

fn four(app: &mut App) {
    grid(app, json!([["idle", "done"], ["site", "pinned"]]));
}

fn held(app: &mut App, dragged: &str, on: &str, region: Region, at: [f32; 2]) {
    let title = app.store.session(dragged).expect("in the fixture").title.clone();
    app.part_mut::<ui_splits::Splits>().held = Some(Held {
        session: dragged.into(),
        title,
        at,
        over: Some(Target {
            session: on.into(),
            region,
        }),
    });
}

/// `idle` with these beside its chat, each named as its row would name it.
fn cards(app: &mut App, keys: &[(&str, &str, Side)]) {
    setup(app);
    let muted = app.look().c.muted_foreground;
    let glyph = |key: &str| match key {
        "changes" => &hero::DOCUMENT_PLUS,
        k if k.starts_with("file:") => &lucide::FILE,
        _ => &lucide::MESSAGE_SQUARE,
    };
    let heads = keys.iter().map(|(key, label, _)| {
        let head = Head {
            icon: icon(glyph(key), if key.starts_with("file:") { 14.0 } else { 16.0 }).color(muted),
            label: (*label).into(),
        };
        (key.to_string(), head)
    });
    let heads = heads.collect();
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    keys.iter().for_each(|(k, _, side)| panes.add("idle", "chat", k, *side));
    panes.light("idle", Some("chat".into()));
    panes.set_heads("idle", heads);
    app.open("idle");
}

fn hint(app: &mut App, side: Side) {
    app.part_mut::<ui_splits::Splits>().panes.hint = Some(Hint {
        row: "idle".into(),
        key: "changes".into(),
        label: Some(if side == Side::Left {
            "Split left"
        } else {
            "Split right"
        }),
        side,
    });
}

/// Two members of a lit group and three of one at rest, as the row draws them.
fn tabs(app: &App) -> El {
    use ui_splits::{row::Tab, tab};
    let look = app.look();
    let c = &look.c;
    let of = |key: &str, label: &str, glyph| Tab {
        key: key.into(),
        icon: icon(glyph, if key.starts_with("file:") { 14.0 } else { 16.0 }).color(c.muted_foreground),
        label: label.into(),
        active: false,
        closes: key != "chat",
        prefetch: None,
    };
    let two = || {
        vec![
            of("chat", "dray / Why does the sidebar jump", &lucide::MESSAGE_SQUARE),
            of("changes", "Diff", &hero::DOCUMENT_PLUS),
        ]
    };
    let three = || [two(), vec![of("file:/a", "splitPanes.ts", &lucide::FILE)]].concat();
    let draw = |id: &str, members: Vec<Tab>, lit: bool, width: f32| {
        let ink = tab::Look {
            tab: id.into(),
            rest: if lit { c.foreground } else { c.muted_foreground },
            hover: c.foreground,
            muted: c.muted_foreground,
        };
        row()
            .key(id.to_string())
            .w(width)
            .h(28.0)
            .radius(8.0)
            .border(1.0, c.hairline_strong)
            .fill(if lit { look.sheet() } else { fade(c.foreground, 0.0) })
            .child(tab::members(app, id, "chat", members, ink, |_, _, _: &mut Tx| {}))
    };
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(12.0)
        .fill(look.frame())
        .child(draw("lit", two(), true, tab::widths(2, true)[0]))
        .child(draw("rest", three(), false, tab::widths(3, false)[0]))
        .child(draw("lit-narrow", two(), true, tab::widths(2, true)[1]))
        .child(draw("rest-narrow", three(), false, tab::widths(3, false)[1]))
}

fn main() {
    snapshot::run(&[
        ("grid-2x2", four),
        ("grid-composing", |app| {
            four(app);
            let typing = Typing {
                session: Some("idle".into()),
                text: "And the phone?".into(),
                ..Typing::default()
            };
            app.act(Action::Typed(typing), &mut Tx::default());
        }),
        ("grid-keys", |app| {
            four(app);
            let held = rune::Mods {
                cmd: true,
                ..Default::default()
            };
            part_splits::Splits.modifiers(held, app);
        }),
        ("grid-narrow", |app| {
            grid(app, json!([["idle"], ["done"], ["site"], ["pinned"], ["working"]]));
        }),
        ("grid-offline", |app| {
            four(app);
            app.answer_with(&["get_session_by_id"], |_, _| Err(json!("offline")));
        }),
        ("drop-side", |app| {
            four(app);
            held(app, "working", "done", Region::Left, [300.0, 600.0]);
        }),
        ("drop-under", |app| {
            four(app);
            held(app, "working", "site", Region::Bottom, [900.0, 330.0]);
        }),
        ("drop-swap", |app| {
            four(app);
            held(app, "idle", "site", Region::Center, [900.0, 220.0]);
        }),
        ("drop-zones", |app| {
            setup(app);
            app.open("idle");
            held(app, "done", "idle", Region::Right, [1000.0, 400.0]);
        }),
        ("drop-long-title", |app| {
            setup(app);
            app.open("done");
            held(app, "idle", "done", Region::Top, [500.0, 120.0]);
        }),
        ("drop-new-task", |app| {
            setup(app);
            app.nav.page = Page::NewTask;
            held(app, "done", EMPTY_VIEW, Region::Right, [900.0, 300.0]);
        }),
        ("cards", |app| cards(app, &[("changes", "Diff", Side::Right)])),
        ("cards-both-sides", |app| {
            cards(
                app,
                &[
                    ("file:/src/lib/splitPanes.ts", "splitPanes.ts", Side::Left),
                    ("page:3", "A page", Side::Right),
                ],
            );
        }),
        ("cards-task", |app| {
            cards(
                app,
                &[("task:working", "Port the settings page to the new wire", Side::Right)],
            );
        }),
        ("cards-dragged", |app| {
            cards(app, &[("changes", "Diff", Side::Right)]);
            let widths = [("chat".to_string(), 600.0), ("changes".to_string(), 300.0)];
            app.part_mut::<ui_splits::Splits>().panes.set_weights("idle", widths);
        }),
        ("split-right", |app| {
            setup(app);
            app.open("idle");
            hint(app, Side::Right);
        }),
        ("split-left-of-two", |app| {
            cards(app, &[("file:/a.ts", "a.ts", Side::Right)]);
            hint(app, Side::Left);
        }),
        ("group-tab", |app| {
            setup(app);
            app.stage((600.0, 190.0), tabs);
        }),
    ]);
}

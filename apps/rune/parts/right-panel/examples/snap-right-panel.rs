//! `./snap right-panel`

use ui_base::rune::{El, Tx, col, el, row, text};
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, Page, PanelTab, Part, Place, TabFacts, Value, fixture, json, kit, snapshot, type_};

const DESK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/desk.png");
const PHONE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/phone.png");
const LOGO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../desktop/public/automedon.png");

/// The parts whose tabs the panel frames, played by one that says a tab's name.
struct Neighbours;

impl Part for Neighbours {
    fn id(&self) -> &'static str {
        "neighbours"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let note = |name: &str| {
            let words = text(format!("{name}: another part's"))
                .font(type_::UI)
                .color(app.look().c.muted_foreground);
            col().w_full().grow(1.0).center().child(words)
        };
        match place {
            Place::Panel(tab, _) => Some(note(&format!("{tab:?}"))),
            Place::Detail(Page::Issues) => Some(note("Issue")),
            Place::Viewer(set, at) => Some(note(&set[at].name)),
            _ => None,
        }
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, _: &App) -> Option<TabFacts> {
        let facts = TabFacts {
            refreshing: Some(false),
            ..TabFacts::default()
        };
        let busy = session == "working";
        match tab {
            PanelTab::Changes => Some(facts),
            PanelTab::Pull if busy => Some(TabFacts { leads: true, ..facts }),
            PanelTab::Docs if busy => Some(facts),
            PanelTab::Issue if session.is_empty() => Some(TabFacts {
                refreshing: Some(true),
                ..facts
            }),
            _ => None,
        }
    }
}

fn todos(done: usize) -> Value {
    let items = [
        "Read the grok ACP capture end to end",
        "Map subagent lifecycle onto the spawning call",
        "Draw background tasks as runs the panel can list, each with its own stop and the words it last said",
        "Kill the whole tree when an open fails",
        "Write the fixture for a refused effort level",
    ];
    let status = |i: usize| match i {
        _ if i < done => "completed",
        _ if i == done => "in_progress",
        _ => "pending",
    };
    let todos: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, t)| json!({ "content": t, "status": status(i) }))
        .collect();
    json!({ "type": "tool_call_started", "callId": "todo", "name": "TodoWrite", "toolType": "other",
        "input": { "todos": todos }, "rawInput": null, "title": null })
}

fn sent(path: &str) -> Value {
    json!({ "type": "user_message", "text": "", "images": [{ "path": path, "url": null, "mimeType": "image/png" }] })
}

/// A tool's read of a picture, as its two events.
fn read(id: &str, name: &str, path: &str) -> [Value; 2] {
    let image = json!({ "path": path, "url": null, "mimeType": "image/png" });
    [
        json!({ "type": "tool_call_started", "callId": id, "name": "Read", "toolType": "other",
            "input": { "file_path": name }, "rawInput": null, "title": null }),
        json!({ "type": "tool_call_completed", "callId": id, "result": { "text": "", "isError": false,
            "structured": null, "exitCode": null, "durationMs": null, "images": [image] } }),
    ]
}

fn said(words: &str) -> Value {
    json!({ "type": "assistant_text", "block": null, "text": words })
}

fn pictures() -> Vec<Value> {
    let mut all = vec![sent(LOGO)];
    all.extend(read(
        "a",
        "/tmp/settings page, before the change, at 1200 by 800 in light mode.png",
        DESK,
    ));
    all.extend(read("b", "/tmp/phone.png", PHONE));
    all.push(said(
        "Recorded it: /home/ada/.dray/browser/recordings/s/upload-retry.mp4",
    ));
    all
}

/// `id` open on `payloads`, its panel showing `tab`, on a sheet `width` across.
fn open(app: &mut App, id: &'static str, payloads: Vec<Value>, older: Option<u64>, tab: Option<PanelTab>) {
    app.use_parts(&[&part_right_panel::RightPanel, &Neighbours]);
    fixture::world(app);
    let events: Vec<_> = payloads
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let mut event = event_json(id, &format!("e{i}"), i as u64, p);
            event["ts"] = json!(format!("2026-01-01T{:02}:40:00Z", 8 + i.min(3)));
            event
        })
        .collect();
    let mut item = serde_json::to_value(app.store.session(id)).expect("an entry");
    item["events"] = json!(events);
    item["olderBefore"] = json!(older);
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open(id);
    part_right_panel::RightPanel.tick(app, &mut Tx::default());
    if let Some(tab) = tab {
        app.act(Action::Panel(Some(tab)), &mut Tx::default());
    }
    part_right_panel::RightPanel.tick(app, &mut Tx::default());
    // The pictures are read on another thread, which a snapshot's one frame outruns.
    std::thread::sleep(std::time::Duration::from_millis(400));
    app.stage((512.0, 640.0), sheet);
}

/// The panel on the card the shell puts it on.
fn sheet(app: &App) -> El {
    let look = app.look();
    let panel = match (app.nav.page, app.nav.session.as_deref()) {
        (Page::Task, Some(id)) => app.draw(Place::RightPanel(id)),
        (page, _) => app.draw(Place::PagePanel(page)),
    };
    let card = kit::shadows(col(), look.shadow("--shadow-sheet"))
        .w_full()
        .h_full()
        .fill(look.sheet())
        .children(panel);
    el().w_full().h_full().child(card)
}

fn ask_plan(app: &mut App, id: &str, plan: &str) {
    let ask = json!({ "type": "permission_requested", "requestId": "p", "toolUseId": "p",
        "toolName": "ExitPlanMode", "input": { "plan": plan }, "options": [] });
    app.store.event("agent_event", &event_json(id, "plan", 90, ask));
    part_right_panel::RightPanel.tick(app, &mut Tx::default());
}

fn more(app: &mut App) {
    let mut all = vec![todos(2)];
    all.extend(pictures());
    open(app, "working", all, None, Some(PanelTab::More));
}

fn show(app: &mut App, tab: PanelTab) {
    app.act(Action::Panel(Some(tab)), &mut Tx::default());
}

fn main() {
    snapshot::run(&[
        ("panel-tabs", |app| {
            open(app, "working", vec![todos(2)], None, None);
            ask_plan(app, "working", include_str!("../fixtures/plan.md"));
            show(app, PanelTab::Changes);
            app.stage((512.0, 200.0), sheet);
        }),
        ("panel-narrow", |app| {
            open(app, "working", vec![todos(2)], None, None);
            ask_plan(app, "working", include_str!("../fixtures/plan.md"));
            show(app, PanelTab::More);
            app.stage((320.0, 420.0), sheet);
        }),
        ("panel-one-tab", |app| {
            open(app, "idle", vec![], None, Some(PanelTab::Changes));
            app.stage((512.0, 200.0), sheet);
        }),
        ("panel-page", |app| {
            open(app, "idle", vec![], None, None);
            app.nav.page = Page::Issues;
            show(app, PanelTab::Issue);
            app.stage((512.0, 200.0), sheet);
        }),
        ("panel-more", more),
        ("panel-more-idle", |app| {
            let mut all = vec![todos(2)];
            all.extend(pictures());
            open(app, "idle", all, None, Some(PanelTab::More));
        }),
        ("panel-bot", |app| {
            let mut all = vec![todos(5)];
            all.extend(pictures());
            open(app, "bot-chat", all, None, Some(PanelTab::More));
            app.stage((512.0, 420.0), sheet);
        }),
        ("panel-toggle", |app| {
            open(app, "idle", vec![], None, None);
            app.stage((120.0, 36.0), |app| {
                row().w_full().h_full().center().children(app.draw(Place::PanelToggle))
            });
        }),
        ("plan", |app| {
            open(app, "idle", vec![], None, None);
            ask_plan(app, "idle", include_str!("../fixtures/plan.md"));
            show(app, PanelTab::Plan);
        }),
        ("attachments-one-side", |app| {
            open(app, "idle", vec![sent(DESK)], None, Some(PanelTab::More));
            app.stage((512.0, 160.0), sheet);
        }),
        ("attachments-empty", |app| {
            open(app, "idle", vec![], Some(400), Some(PanelTab::More));
            app.stage((512.0, 160.0), sheet);
        }),
        ("attachments-loading", |app| {
            open(app, "idle", vec![sent(DESK)], Some(400), Some(PanelTab::More));
            part_right_panel::stage_loading(app, false);
            app.stage((512.0, 160.0), sheet);
        }),
        ("attachments-failed", |app| {
            open(app, "idle", vec![sent(DESK)], Some(400), Some(PanelTab::More));
            part_right_panel::stage_loading(app, true);
            app.stage((512.0, 160.0), sheet);
        }),
        ("attachments-broken", |app| {
            open(app, "idle", vec![sent("/nowhere/gone.png")], None, Some(PanelTab::More));
            app.stage((512.0, 160.0), sheet);
        }),
        ("attachments-many", |app| {
            // One picture by fourteen paths.
            let path = |i| DESK.replace("/desk", &format!("{}/desk", "/.".repeat(i)));
            let all = (0..14).map(|i| sent(&path(i))).collect();
            open(app, "idle", all, None, Some(PanelTab::More));
        }),
    ]);
}

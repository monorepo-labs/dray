//! Stands in for the browser, and does what the files and terminal parts do to
//! the store, with nothing read and no shell behind it.

use std::collections::HashMap;

use rune::{Color, El, Tx, canvas, el, icon};
use ui_base::cloud::{LOCAL, Server, ServerStatus};
use ui_base::icons::dray;
use ui_base::store::fixture::session_json;
use ui_base::{Action, App, FileAsk, Part, Tab, TabAct, TermAct, Value, View, fixture, json};

#[derive(Clone)]
pub struct Own {
    pub key: String,
    pub label: String,
}

/// Each browser's pages, and the one it shows.
#[derive(Default)]
pub struct Kept {
    pub rows: HashMap<String, Vec<Own>>,
    pub lit: HashMap<String, String>,
    /// Holds a file open, as Docs does over unsaved edits.
    pub holds: bool,
    /// Its pages ask before they go, and stay until told.
    pub asks: bool,
}

impl Kept {
    pub fn add(&mut self, row: &str, key: &str, label: &str) {
        let own = Own {
            key: key.into(),
            label: label.into(),
        };
        self.rows.entry(row.into()).or_default().push(own);
        self.lit.insert(row.into(), key.into());
    }
}

/// Two pages and a file.
pub fn fill(app: &mut App, row: &str) {
    let kept = app.part_mut::<Kept>();
    kept.add(row, "blank:0", "New tab");
    kept.add(row, "page:1", "Rune — a native UI toolkit for Rust");
    app.store.files.open(row, "/a/ViewTabs.tsx", None);
}

/// A row's own terminal, lit.
pub fn terminal(app: &mut App, row: &str) {
    let tab = app.store.new_terminal(row, LOCAL, false, None);
    app.store.terminals.light(row, &tab.key);
    app.store.terminals.add(row, tab);
}

pub struct Holder;

impl Part for Holder {
    fn id(&self) -> &'static str {
        "holder"
    }

    fn tabs(&self, view: View, row: &str, app: &App) -> Option<Vec<Tab>> {
        let kept = app.part::<Kept>().filter(|_| view == View::Browser)?;
        let own = kept.rows.get(row)?.iter();
        let lit = kept.lit.get(row);
        let muted = app.look().c.muted_foreground;
        Some(
            own.map(|o| Tab {
                active: lit == Some(&o.key),
                duplicates: o.key.starts_with("page:"),
                fill: o.key.starts_with("page:").then(|| Color::srgb(0x1b1f3a)),
                ..Tab::new(&o.key, mark(&o.key, muted), &o.label)
            })
            .collect(),
        )
    }

    fn tab(&self, row: &str, act: TabAct, app: &mut App, _: &mut Tx) -> Option<Value> {
        let kept = app.part_mut::<Kept>();
        let has = |kept: &Kept, key: &str| kept.rows.get(row)?.iter().find(|o| o.key == key).cloned();
        match act {
            TabAct::Pick(key) => {
                has(kept, key)?;
                kept.lit.insert(row.into(), key.into());
                Some(Value::Null)
            }
            TabAct::Close(key) => {
                let own = has(kept, key)?;
                if kept.asks && key.starts_with("page:") {
                    return Some(json!({ "label": own.label }));
                }
                let tabs = kept.rows.get_mut(row)?;
                tabs.retain(|o| o.key != key);
                let next = tabs.last().map(|o| o.key.clone());
                if kept.lit.get(row).is_some_and(|k| k == key) {
                    kept.lit.remove(row);
                    next.map(|n| kept.lit.insert(row.into(), n));
                }
                Some(json!({ "label": own.label }))
            }
            TabAct::Reopen(_, was) => {
                let lit = kept.lit.clone();
                kept.add(row, "blank:9", was["label"].as_str().unwrap_or("Back"));
                kept.lit = lit;
                Some(json!("blank:9"))
            }
            TabAct::NewPage => {
                kept.add(row, "blank:7", "New tab");
                Some(json!("blank:7"))
            }
            TabAct::Duplicate(_) => Some(Value::Null),
        }
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        if let Action::File { files, path, ask } = action {
            let holds = app.part::<Kept>().is_some_and(|k| k.holds);
            let open = &mut app.store.files;
            match ask {
                FileAsk::Activate => open.activate(files, path),
                FileAsk::Reopen => drop(open.reopen(files, path)),
                FileAsk::Close if holds => {}
                FileAsk::Close => {
                    open.close(files, path);
                    let (session, key) = (files.clone(), format!("file:{path}"));
                    app.act(Action::TabClosed { session, key }, tx);
                }
            }
            return true;
        }
        let Action::Terminal(act) = action else { return false };
        let tabs = &mut app.store.terminals;
        match act {
            TermAct::Open(row, tab) => {
                tabs.add(row, tab.clone());
                tabs.light(row, &tab.key);
            }
            TermAct::Restore(row, tab) => tabs.add(row, tab.clone()),
            TermAct::Light(row, key) => tabs.light(row, key),
            TermAct::Unlight(row) => tabs.unlight(row),
            TermAct::Close(row, key) => tabs.remove(row, key),
            TermAct::Focus(_) => {}
        }
        true
    }
}

fn mark(key: &str, muted: Color) -> El {
    if key.starts_with("blank:") {
        return icon(&dray::GLOBE_FILLED, 16.0).color(muted);
    }
    let disc = rune::Shape::new().fill_svg("M8 0a8 8 0 1 0 0 16A8 8 0 0 0 8 0Z", Color::srgb(0xf59e0b));
    el().size(16.0, 16.0)
        .child(canvas(disc.view_box(16.0, 16.0)).size(16.0, 16.0))
}

fn entry(id: &str, title: &str, at: &str, more: Value) -> Value {
    let mut item = session_json(
        id,
        title,
        &format!("2026-01-01T{at}:00Z"),
        json!({ "projectPath": fixture::DRAY, "cwd": fixture::DRAY }),
    );
    if let (Some(item), Value::Object(more)) = (item.as_object_mut(), more) {
        item.extend(more);
    }
    item
}

/// A bot's chat, two tasks under it, and one whose worktree was deleted.
#[allow(dead_code)]
pub fn bot_sessions() -> Value {
    let under = |more: Value| {
        let mut all = json!({ "parentSessionId": "bot-chat" });
        if let (Some(all), Value::Object(more)) = (all.as_object_mut(), more) {
            all.extend(more);
        }
        all
    };
    json!([
        entry(
            "bot-chat",
            "Developer",
            "11:52",
            json!({ "cwd": "/home/ada/.dray/bots/developer" })
        ),
        entry("task-a", "Fix the flaky login test", "11:41", under(json!({}))),
        entry(
            "task-b",
            "Port the settings page",
            "11:59",
            under(json!({ "status": "in_progress" }))
        ),
        entry(
            "task-gone",
            "Bump the toolchain",
            "10:00",
            under(json!({ "worktreeRemoved": true }))
        ),
    ])
}

/// The same task on another machine.
#[allow(dead_code)]
pub fn far_sessions() -> Value {
    let far = json!({ "projectPath": "dray://mini/home/ada/dray", "cwd": "dray://mini/home/ada/dray" });
    json!([entry("idle", "Why does the sidebar jump", "09:12", far)])
}

/// The scratch server's own session, to lay beside the React app's.
#[allow(dead_code)]
pub fn seeded_sessions() -> Value {
    let at = json!({ "projectPath": "/home/ada/acme-web", "cwd": "/home/ada/acme-web" });
    json!([entry("login", "Fix the login redirect", "09:12", at)])
}

/// A review session its parent hides.
#[allow(dead_code)]
pub fn hidden_sessions() -> Value {
    json!([
        entry(
            "idle",
            "Why does the sidebar jump when a pull request merges",
            "09:12",
            json!({})
        ),
        entry(
            "review",
            "Review the fix",
            "09:30",
            json!({ "hidden": true, "parentSessionId": "idle" })
        ),
    ])
}

/// Two more machines this app reaches.
pub fn machines(app: &App) {
    let machine = |id: &str, name: &str| Server {
        id: id.into(),
        name: name.into(),
        status: ServerStatus::Connected,
        ..Server::default()
    };
    app.cloud
        .set_servers(vec![machine("mini", "Mac mini"), machine("hz", "Hetzner")]);
}

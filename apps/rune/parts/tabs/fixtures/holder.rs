//! Stands in for the parts that keep a view's own tabs: the browser and Files.
//! It does what the terminal part does to the store, with no shell behind it.

use std::collections::HashMap;

use part_tabs::Machine;
use rune::{Color, El, Tx, canvas, el, icon};
use ui_base::icons::{dray, lucide};
use ui_base::store::LOCAL;
use ui_base::store::fixture::session_json;
use ui_base::{Action, App, Part, Tab, TabAct, TermAct, Value, View, fixture, json};

#[derive(Clone)]
pub struct Own {
    pub view: View,
    pub key: String,
    pub label: String,
}

/// Each row's tabs, and the one each view shows.
#[derive(Default)]
pub struct Kept {
    pub rows: HashMap<String, Vec<Own>>,
    pub lit: HashMap<(String, View), String>,
    pub calls: Vec<String>,
    /// Refuses to close, as Files does over unsaved work.
    pub holds: bool,
}

impl Kept {
    pub fn add(&mut self, row: &str, view: View, key: &str, label: &str) {
        let own = Own {
            view,
            key: key.into(),
            label: label.into(),
        };
        self.rows.entry(row.into()).or_default().push(own);
        self.lit.insert((row.into(), view), key.into());
    }

    /// Two pages and a file.
    pub fn fill(&mut self, row: &str) {
        self.add(row, View::Browser, "blank:0", "New tab");
        self.add(row, View::Browser, "page:1", "Rune — a native UI toolkit for Rust");
        self.add(row, View::Files, "file:/a/ViewTabs.tsx", "ViewTabs.tsx");
    }

    #[allow(dead_code)]
    pub fn crowd(&mut self, row: &str, n: usize) {
        for i in 0..n {
            self.add(row, View::Files, &format!("file:/a/{i}.rs"), &format!("part_{i}.rs"));
        }
    }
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
        let kept = app.part::<Kept>()?;
        let own = kept.rows.get(row)?.iter().filter(|o| o.view == view);
        let lit = kept.lit.get(&(row.to_string(), view));
        let muted = app.look().c.muted_foreground;
        Some(
            own.map(|o| Tab {
                active: lit == Some(&o.key),
                duplicates: o.key.starts_with("page:"),
                fill: o.key.starts_with("page:").then(|| Color::srgb(0x1b1f3a)),
                ..Tab::new(&o.key, mark(view, &o.key, muted), &o.label)
            })
            .collect(),
        )
    }

    fn tab(&self, row: &str, act: TabAct, app: &mut App, _: &mut Tx) -> Option<Value> {
        let kept = app.part_mut::<Kept>();
        kept.calls.push(format!("{row} {act:?}"));
        let has = |kept: &Kept, key: &str| kept.rows.get(row)?.iter().find(|o| o.key == key).cloned();
        match act {
            TabAct::Pick(key) => {
                let view = has(kept, key)?.view;
                kept.lit.insert((row.into(), view), key.into());
                Some(Value::Null)
            }
            TabAct::Close(_) if kept.holds => Some(json!(false)),
            TabAct::Close(key) => {
                let own = has(kept, key)?;
                let tabs = kept.rows.get_mut(row)?;
                tabs.retain(|o| o.key != key);
                let next = tabs.iter().rfind(|o| o.view == own.view).map(|o| o.key.clone());
                let lit = (row.to_string(), own.view);
                if kept.lit.get(&lit).is_some_and(|k| k == key) {
                    kept.lit.remove(&lit);
                    next.map(|n| kept.lit.insert(lit, n));
                }
                Some(json!({ "label": own.label }))
            }
            TabAct::Reopen(key, was) => {
                let view = if key.starts_with("file:") {
                    View::Files
                } else {
                    View::Browser
                };
                let key = if view == View::Files {
                    key.to_string()
                } else {
                    "blank:9".into()
                };
                let lit = kept.lit.clone();
                kept.add(row, view, &key, was["label"].as_str().unwrap_or("Back"));
                kept.lit = lit;
                Some(json!(key))
            }
            TabAct::NewPage => {
                kept.add(row, View::Browser, "blank:7", "New tab");
                Some(json!("blank:7"))
            }
            TabAct::Duplicate(_) => Some(Value::Null),
        }
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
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

fn mark(view: View, key: &str, muted: Color) -> El {
    match view {
        View::Files => icon(&lucide::FILE, 14.0).color(muted),
        _ if key.starts_with("blank:") => icon(&dray::GLOBE_FILLED, 16.0).color(muted),
        _ => {
            let disc = rune::Shape::new().fill_svg("M8 0a8 8 0 1 0 0 16A8 8 0 0 0 8 0Z", Color::srgb(0xf59e0b));
            el().size(16.0, 16.0)
                .child(canvas(disc.view_box(16.0, 16.0)).size(16.0, 16.0))
        }
    }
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

#[allow(dead_code)]
pub fn machines() -> Vec<Machine> {
    let machine = |id: &str, name: &str| Machine {
        id: id.into(),
        name: name.into(),
    };
    vec![machine("mini", "Mac mini"), machine("hz", "Hetzner")]
}

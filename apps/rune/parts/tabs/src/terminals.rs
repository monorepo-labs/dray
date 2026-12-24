//! A row's terminals as tabs. The terminal part keeps them in `store.terminals`
//! and takes orders as `Action::Terminal`; this says both in the row's terms.

use rune::Tx;
use ui_base::store::TermTab;
use ui_base::store::terminals::is_terminal_key;
use ui_base::{Action, App, Tab, TabAct, TermAct, TerminalPlace, Value};

use crate::marks::Mark;
use crate::order::Key;
use crate::row::{machine_of, server_name};

pub fn tabs(app: &App, row: &str) -> Vec<Tab> {
    let own = machine_of(app, row);
    let lit = app.store.terminals.lit(row).map(|t| &t.key);
    let tab = |t: &TermTab| Tab {
        active: lit == Some(&t.key),
        fixed: true,
        machine: (t.server != own).then(|| server_name(app, &t.server)),
        task: t.session.clone(),
        ..Tab::new(&t.key, Mark::Terminal.el(app, app.look().c.muted_foreground), t.label())
    };
    app.store.terminals.tabs(row).iter().map(tab).collect()
}

/// `None` for a key that is no terminal's.
pub fn act(app: &mut App, row: &str, act: TabAct, tx: &mut Tx) -> Option<Value> {
    let (TabAct::Pick(key) | TabAct::Close(key) | TabAct::Reopen(key, _)) = act else {
        return None;
    };
    if !is_terminal_key(key) {
        return None;
    }
    let (row, key) = (row.to_string(), key.to_string());
    let ask = match act {
        TabAct::Pick(_) => TermAct::Light(row, key),
        TabAct::Close(_) => TermAct::Close(row, key),
        _ => {
            let tab = app.store.terminal_of(&row, &key)?;
            TermAct::Restore(row, tab)
        }
    };
    app.act(Action::Terminal(ask), tx);
    Some(Value::Null)
}

/// A new shell in `row`, lit and given the keys. Answers its key.
pub fn open(app: &mut App, row: &str, place: &TerminalPlace, tx: &mut Tx) -> Key {
    let (server, home, task) = match place {
        TerminalPlace::Own { server } => (server, false, None),
        TerminalPlace::Task { server, session, .. } => (server, false, Some(session.as_str())),
        TerminalPlace::Machine { server } => (server, true, None),
    };
    let tab = app.store.new_terminal(row, server, home, task);
    let key = tab.key.clone();
    app.act(Action::Terminal(TermAct::Open(row.into(), tab)), tx);
    key
}

//! Which terminal tabs each row holds, and the one lit in it (`lib/terminal.ts`).
//! The titlebar draws these; the terminal part fills them. Only the part writes
//! here: anyone else asks it with `Action::Terminal`.
//!
//! In memory alone. A restart closes the tabs, and a shell still running on its
//! server is joined again by opening one.

use std::collections::{HashMap, HashSet};

use crate::{LOCAL, Store};

/// A terminal in a row: the session's own, in its folder on its machine, or one
/// at `server`'s home folder. `n` numbers it among the row's terminals of its
/// kind on that machine, and names its tab. `session` is a task's own terminal
/// held in its bot's row: the task it runs for; `None` where that is the row.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TermTab {
    pub key: String,
    pub server: String,
    pub home: bool,
    pub n: u32,
    pub session: Option<String>,
}

/// The New task page's row, which holds terminals at each machine's home.
pub const NEW_TASK_ROW: &str = "new-task";
const OWN: &str = "terminal";
const HOME: &str = "terminal:home:";
const TASK: &str = "terminal:task:";

/// The first keeps the bare name it had when a row held one, as terminal.rs's ids do.
pub fn numbered(base: &str, n: u32) -> String {
    if n > 1 { format!("{base}#{n}") } else { base.into() }
}

/// The key of a row's own `n`th terminal.
pub fn own_terminal(n: u32) -> String {
    numbered(OWN, n)
}

/// The key of a row's `n`th terminal at `server`'s home folder.
pub fn home_terminal(server: &str, n: u32) -> String {
    numbered(&format!("{HOME}{server}"), n)
}

/// The key of `session`'s `n`th terminal, held in another row.
pub fn task_terminal(session: &str, n: u32) -> String {
    numbered(&format!("{TASK}{session}"), n)
}

/// Whether a tab's key is a terminal's.
pub fn is_terminal_key(key: &str) -> bool {
    key == OWN || key.starts_with("terminal#") || key.starts_with("terminal:")
}

impl TermTab {
    /// What its tab says, and what `dray terminal --tab` names it by.
    pub fn label(&self) -> String {
        if self.n > 1 {
            format!("Terminal {}", self.n)
        } else {
            "Terminal".into()
        }
    }

    /// The session its shell belongs to on its server, which keys it there.
    pub fn shell<'a>(&'a self, row: &'a str) -> &'a str {
        self.session.as_deref().unwrap_or(row)
    }
}

#[derive(Debug, Default)]
pub struct Terminals {
    rows: HashMap<String, Vec<TermTab>>,
    lit: HashMap<String, String>,
}

impl Terminals {
    pub fn tabs(&self, row: &str) -> &[TermTab] {
        self.rows.get(row).map_or(&[], Vec::as_slice)
    }

    /// The row's tab on screen, or `None` while it shows something else.
    pub fn lit(&self, row: &str) -> Option<&TermTab> {
        let key = self.lit.get(row)?;
        self.tabs(row).iter().find(|t| t.key == *key)
    }

    pub fn holds(&self, row: &str, key: &str) -> bool {
        self.tabs(row).iter().any(|t| t.key == key)
    }

    /// Puts the tab in `row` where it is not.
    pub fn add(&mut self, row: &str, tab: TermTab) {
        if !self.holds(row, &tab.key) {
            self.rows.entry(row.into()).or_default().push(tab);
        }
    }

    pub fn light(&mut self, row: &str, key: &str) {
        self.lit.insert(row.into(), key.into());
    }

    pub fn unlight(&mut self, row: &str) {
        self.lit.remove(row);
    }

    pub fn remove(&mut self, row: &str, key: &str) {
        if let Some(tabs) = self.rows.get_mut(row) {
            tabs.retain(|t| t.key != key);
            if tabs.is_empty() {
                self.rows.remove(row);
            }
        }
        if self.lit.get(row).is_some_and(|k| k == key) {
            self.lit.remove(row);
        }
    }

    /// The tabs other rows hold for `session`'s own terminals, each with its row.
    pub fn held_for(&self, session: &str) -> Vec<(String, TermTab)> {
        let of = |(row, tab): (&String, &TermTab)| (row.clone(), tab.clone());
        self.all()
            .filter(|(_, t)| t.session.as_deref() == Some(session))
            .map(of)
            .collect()
    }

    fn all(&self) -> impl Iterator<Item = (&String, &TermTab)> {
        self.rows
            .iter()
            .flat_map(|(row, tabs)| tabs.iter().map(move |t| (row, t)))
    }

    /// A new tab of a kind on `server`, on the lowest number the shell's tabs
    /// leave free in any row, as the server numbers one an agent opens. Where
    /// `numbers` is false, the one tab that server can hold.
    pub fn next(&self, row: &str, server: &str, home: bool, session: Option<&str>, numbers: bool) -> TermTab {
        let task = session.filter(|s| !home && *s != row);
        let shell = task.unwrap_or(row);
        let taken: HashSet<u32> = self
            .all()
            .filter(|(r, t)| t.server == server && t.home == home && (if home { r } else { t.shell(r) }) == shell)
            .map(|(_, t)| t.n)
            .collect();
        let mut n = 1;
        while numbers && taken.contains(&n) {
            n += 1;
        }
        let key = match task {
            Some(task) => task_terminal(task, n),
            None if home => home_terminal(server, n),
            None => own_terminal(n),
        };
        TermTab {
            key,
            server: server.into(),
            home,
            n,
            session: task.map(Into::into),
        }
    }
}

impl Store {
    /// A new terminal for `row`, not yet in it: open it with `Action::Terminal`.
    /// `session` asks for a task's own terminal, in its bot's row.
    pub fn new_terminal(&self, row: &str, server: &str, home: bool, session: Option<&str>) -> TermTab {
        self.terminals
            .next(row, server, home, session, self.numbers_terminals(server))
    }

    /// Whether `server` keeps a row's terminals apart by number. An older one
    /// ignores `n`, so a second tab there joined the first one's shell and its
    /// close ended it. This computer's server is this build's own.
    pub fn numbers_terminals(&self, server: &str) -> bool {
        server == LOCAL || self.numbering.contains(server)
    }

    /// The tab a key stands for in `row`; `None` for a key that is no terminal's.
    pub fn terminal_of(&self, row: &str, key: &str) -> Option<TermTab> {
        let (base, n) = match key.rsplit_once('#') {
            Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (base, n.parse().ok()?),
            _ => (key, 1),
        };
        let tab = |server: &str, home, session: Option<&str>| TermTab {
            key: key.into(),
            server: server.into(),
            home,
            n,
            session: session.map(Into::into),
        };
        if base == OWN {
            return Some(tab(self.server_of(row), false, None));
        }
        if let Some(server) = base.strip_prefix(HOME) {
            return Some(tab(server, true, None));
        }
        let task = base.strip_prefix(TASK)?;
        Some(tab(self.server_of(task), false, Some(task)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // "numbering a row's terminals" and "a bot's task lit in its row" in
    // terminal.test.ts, bar the cases that close a shell: those sit in the part.

    fn open(t: &mut Terminals, row: &str, server: &str, home: bool, session: Option<&str>) -> TermTab {
        let tab = t.next(row, server, home, session, server != "old");
        t.add(row, tab.clone());
        tab
    }

    #[test]
    fn every_pick_opens_a_new_tab_on_the_lowest_number_free() {
        let mut t = Terminals::default();
        let first = open(&mut t, "n1", LOCAL, false, None);
        let second = open(&mut t, "n1", LOCAL, false, None);
        assert_eq!([&*first.key, &*second.key], ["terminal", "terminal#2"]);
        assert_eq!([first.label(), second.label()], ["Terminal", "Terminal 2"]);
        t.remove("n1", &first.key);
        assert_eq!(t.next("n1", LOCAL, false, None, true).n, 1);
    }

    #[test]
    fn each_machine_and_kind_is_numbered_on_its_own() {
        let mut t = Terminals::default();
        open(&mut t, "n2", LOCAL, false, None);
        let home = TermTab {
            key: "terminal:home:vps".into(),
            server: "vps".into(),
            home: true,
            n: 1,
            session: None,
        };
        assert_eq!(t.next("n2", "vps", true, None, true), home);
    }

    #[test]
    fn a_server_that_cannot_number_them_keeps_one_tab_per_kind() {
        let mut t = Terminals::default();
        let first = open(&mut t, "n3", "old", true, None);
        assert_eq!(t.next("n3", "old", true, None, false), first);
    }

    #[test]
    fn a_key_reads_back_to_its_tab() {
        let store = Store::default();
        let tab = |server: &str, key: &str, home, n| TermTab {
            key: key.into(),
            server: server.into(),
            home,
            n,
            session: None,
        };
        let read = |key: &str| store.terminal_of("r", key);
        assert_eq!(read("terminal#3"), Some(tab(LOCAL, "terminal#3", false, 3)));
        assert_eq!(
            read("terminal:home:vps#2"),
            Some(tab("vps", "terminal:home:vps#2", true, 2))
        );
        assert_eq!(read("terminal").map(|t| t.n), Some(1));
        assert_eq!(read("files"), None);
        assert!(is_terminal_key("terminal#3") && is_terminal_key("terminal:home:vps") && !is_terminal_key("files"));
    }

    #[test]
    fn a_task_key_reads_back_to_the_task() {
        let tab = Store::default().terminal_of("bot", "terminal:task:t9#2").unwrap();
        assert_eq!((tab.n, tab.home, tab.session.as_deref()), (2, false, Some("t9")));
        assert_eq!(tab.server, LOCAL);
    }

    #[test]
    fn a_tasks_own_terminal_opens_on_the_tasks_machine() {
        let t = Terminals::default();
        let task = t.next("bot1", "far", false, Some("task1"), true);
        assert_eq!((&*task.key, &*task.server, task.n), ("terminal:task:task1", "far", 1));
        assert_eq!(task.session.as_deref(), Some("task1"));
        // Opened from the bot's row, it is the bot chat's own.
        let own = t.next("bot1", LOCAL, false, Some("bot1"), true);
        assert_eq!((&*own.key, own.session), ("terminal", None));
        // A machine's home stays the row's.
        assert_eq!(t.next("bot1", LOCAL, true, Some("task1"), true).session, None);
    }

    #[test]
    fn a_tasks_terminals_are_numbered_in_any_row() {
        let mut t = Terminals::default();
        open(&mut t, "task2", "far", false, None);
        assert_eq!(t.next("bot2", "far", false, Some("task2"), true).n, 2);
    }
}

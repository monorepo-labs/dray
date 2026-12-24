//! A bot's row: its tasks open as tabs, and its Diff and Files tabs, each on a
//! session it picked (`lib/taskTabs.ts`).

use std::collections::HashMap;

use ui_base::View;
use ui_base::store::time::millis;

/// A task open as a tab in its bot's row. The title is kept from when it was
/// opened, since a settled task leaves the active list and would lose its name.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskTab {
    pub session: String,
    pub title: String,
}

/// Each bot's open task tabs, in the order they were opened. Keyed on the bot
/// rather than its chat, since switching agent starts a new session and the
/// tabs must stay. In memory: a restart closes them.
pub type TaskTabs = HashMap<String, Vec<TaskTab>>;

/// Adds `tab` to `bot`'s row, or leaves the row alone where it is open.
pub fn open_task_tab(tabs: &mut TaskTabs, bot: &str, tab: TaskTab) {
    let row = tabs.entry(bot.into()).or_default();
    if !row.iter().any(|t| t.session == tab.session) {
        row.push(tab);
    }
}

/// Takes `session` out of every row, which is also what a deleted task needs.
pub fn close_task_tab(tabs: &mut TaskTabs, session: &str) {
    tabs.values_mut().for_each(|row| row.retain(|t| t.session != session));
    tabs.retain(|_, row| !row.is_empty());
}

/// Whose row the screen draws, and the task lit in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub bot: String,
    /// The bot's current chat session, since that is what the row's chat tab shows.
    pub owner: String,
    pub lit: Option<String>,
}

/// The bot whose row holds `session` as a task tab, where it was last stepped
/// into through that row (`via`); ⌘-click clears `via`, so a task reached that
/// way draws its own row.
fn row_bot_of<'a>(tabs: &TaskTabs, session: &str, via: Option<&'a str>) -> Option<&'a str> {
    via.filter(|bot| {
        tabs.get(*bot)
            .is_some_and(|row| row.iter().any(|t| t.session == session))
    })
}

/// The selected bot chat's own row, or, with one of its tasks picked from that
/// row, still the bot's with the task lit in it.
pub fn strip_of(
    tabs: &TaskTabs,
    selected: Option<&str>,
    selected_bot: Option<&str>,
    via: Option<&str>,
    chat_of: impl Fn(&str) -> Option<String>,
) -> Option<Strip> {
    let selected = selected?;
    if let Some(bot) = selected_bot {
        return Some(Strip {
            bot: bot.into(),
            owner: selected.into(),
            lit: None,
        });
    }
    let bot = row_bot_of(tabs, selected, via)?;
    Some(Strip {
        bot: bot.into(),
        owner: chat_of(bot)?,
        lit: Some(selected.into()),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Changes,
    Files,
}

impl PickKind {
    pub fn view(self) -> View {
        match self {
            PickKind::Changes => View::Changes,
            PickKind::Files => View::Files,
        }
    }
}

/// A Diff or Files tab in a bot's row, showing whichever session the reader
/// picked in its side column. `target` is a task, or for Files the bot itself,
/// whose folder holds its instructions and memory.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub id: String,
    pub kind: PickKind,
    pub target: String,
}

impl Pick {
    /// The session it shows: its task, or the bot's own chat for the bot itself.
    pub fn session<'a>(&'a self, of: &'a Strip) -> &'a str {
        if self.target == of.bot { &of.owner } else { &self.target }
    }

    /// Its view's key, which is its open files' too. Per tab *and* session, so
    /// each tab keeps its own files and picking another task brings that task's set up.
    pub fn key(&self, of: &Strip) -> String {
        format!("{}{}", self.prefix(), self.session(of))
    }

    /// What every key it has had starts with.
    pub fn prefix(&self) -> String {
        format!("pick:{}:", self.id)
    }
}

/// Each bot's pick tabs, keyed like [`TaskTabs`]. In memory, the same bargain.
pub type Picks = HashMap<String, Vec<Pick>>;

pub fn close_pick(picks: &mut Picks, bot: &str, id: &str) {
    if let Some(row) = picks.get_mut(bot) {
        row.retain(|p| p.id != id);
    }
    picks.retain(|_, row| !row.is_empty());
}

pub fn repick(picks: &mut Picks, bot: &str, id: &str, target: &str) {
    let row = picks.get_mut(bot).into_iter().flatten();
    row.filter(|p| p.id == id).for_each(|p| p.target = target.into());
}

/// Closes the tabs showing `target`, every kind or only `kind`: a deleted task
/// or worktree leaves nothing to show, a settled task no files to open.
pub fn close_picks_on(picks: &mut Picks, target: &str, kind: Option<PickKind>) {
    let gone = |p: &Pick| p.target == target && kind.is_none_or(|k| k == p.kind);
    picks.values_mut().for_each(|row| row.retain(|p| !gone(p)));
    picks.retain(|_, row| !row.is_empty());
}

/// What a new pick opens on. Files opens the bot's own folder; Diff, which the
/// folder has none of, the task last at work. `None` with nothing to diff.
/// `tasks` is each one's id and when it last moved.
pub fn new_pick_target<'a>(kind: PickKind, bot: &'a str, tasks: &[(&'a str, &str)]) -> Option<&'a str> {
    match kind {
        PickKind::Files => Some(bot),
        PickKind::Changes => newest_session(tasks),
    }
}

/// The session whose last turn started or ended most recently.
pub fn newest_session<'a>(tasks: &[(&'a str, &str)]) -> Option<&'a str> {
    let mut best: Option<(&str, i64)> = None;
    for (id, modified) in tasks {
        let at = millis(modified);
        if best.is_none_or(|(_, held)| at > held) {
            best = Some((id, at));
        }
    }
    best.map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str) -> TaskTab {
        TaskTab {
            session: id.into(),
            title: id.to_uppercase(),
        }
    }

    fn pick(id: &str, kind: PickKind, target: &str) -> Pick {
        Pick {
            id: id.into(),
            kind,
            target: target.into(),
        }
    }

    fn picks(rows: &[(&str, &[Pick])]) -> Picks {
        rows.iter().map(|(bot, row)| (bot.to_string(), row.to_vec())).collect()
    }

    fn ids(row: &[Pick]) -> Vec<&str> {
        row.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn a_task_opens_once_and_in_order() {
        let mut tabs = TaskTabs::new();
        for id in ["a", "b", "a"] {
            open_task_tab(&mut tabs, "bot", task(id));
        }
        assert_eq!(tabs["bot"], [task("a"), task("b")]);
    }

    #[test]
    fn a_task_closes_from_every_row_and_drops_an_emptied_one() {
        let start = TaskTabs::from([
            ("bot".into(), vec![task("a"), task("b")]),
            ("other".into(), vec![task("a")]),
        ]);
        let mut tabs = start.clone();
        close_task_tab(&mut tabs, "a");
        assert_eq!(tabs, TaskTabs::from([("bot".into(), vec![task("b")])]));
        let mut tabs = start.clone();
        close_task_tab(&mut tabs, "zzz");
        assert_eq!(tabs, start);
    }

    #[test]
    fn the_bots_row_stays_over_its_lit_task_only_when_stepped_into_from_it() {
        let tabs = TaskTabs::from([("bot".into(), vec![task("a")])]);
        let chat_of = |bot: &str| (bot == "bot").then(|| "chat".to_string());
        let strip = |lit: Option<&str>| {
            Some(Strip {
                bot: "bot".into(),
                owner: "chat".into(),
                lit: lit.map(Into::into),
            })
        };
        assert_eq!(strip_of(&tabs, Some("chat"), Some("bot"), None, chat_of), strip(None));
        assert_eq!(strip_of(&tabs, Some("a"), None, Some("bot"), chat_of), strip(Some("a")));
        // ⌘-click clears `via`: the task stands alone.
        assert_eq!(strip_of(&tabs, Some("a"), None, None, chat_of), None);
        // A session the row does not hold.
        assert_eq!(strip_of(&tabs, Some("b"), None, Some("bot"), chat_of), None);
        assert_eq!(strip_of(&tabs, None, None, Some("bot"), chat_of), None);
        // A bot with no chat left has no row to draw.
        assert_eq!(strip_of(&tabs, Some("a"), None, Some("bot"), |_| None), None);
    }

    #[test]
    fn a_bots_tabs_stay_across_an_agent_switch() {
        let tabs = TaskTabs::from([("bot".into(), vec![task("a")])]);
        // The chat moved to a new session; the tabs are the bot's, not the session's.
        let strip = strip_of(&tabs, Some("a"), None, Some("bot"), |_| Some("switched".into())).unwrap();
        assert_eq!((strip.owner.as_str(), strip.lit.as_deref()), ("switched", Some("a")));
    }

    #[test]
    fn picks_hold_several_of_one_kind_and_repick_and_close_one() {
        let d = pick("1", PickKind::Changes, "a");
        let mut tabs = picks(&[(
            "bot",
            &[
                d.clone(),
                pick("3", PickKind::Changes, "a"),
                pick("2", PickKind::Files, "bot"),
            ],
        )]);
        repick(&mut tabs, "bot", "3", "b");
        assert_eq!(tabs["bot"][1], pick("3", PickKind::Changes, "b"));
        assert_eq!(tabs["bot"][0].target, "a");
        close_pick(&mut tabs, "bot", "1");
        assert_eq!(ids(&tabs["bot"]), ["3", "2"]);
        let mut only = picks(&[("bot", &[d])]);
        close_pick(&mut only, "bot", "1");
        assert!(only.is_empty());
    }

    #[test]
    fn a_deleted_task_closes_every_pick_on_it() {
        let d = pick("1", PickKind::Changes, "a");
        let f = pick("2", PickKind::Files, "bot");
        let start = picks(&[
            ("bot", &[d.clone(), f.clone()]),
            ("other", &[pick("9", PickKind::Changes, "a")]),
        ]);
        let closed = |mut tabs: Picks, target, kind| {
            close_picks_on(&mut tabs, target, kind);
            tabs
        };
        assert_eq!(
            closed(start.clone(), "a", None),
            picks(&[("bot", std::slice::from_ref(&f))])
        );
        assert_eq!(closed(start.clone(), "zzz", None), start);
        let both = picks(&[("bot", &[d.clone(), pick("2", PickKind::Files, "a")])]);
        let files = Some(PickKind::Files);
        assert_eq!(closed(both, "a", files), picks(&[("bot", std::slice::from_ref(&d))]));
        assert_eq!(
            closed(picks(&[("bot", std::slice::from_ref(&d))]), "a", files),
            picks(&[("bot", &[d])])
        );
    }

    #[test]
    fn a_picks_key_is_its_tab_and_the_session_it_shows() {
        let row = Strip {
            bot: "bot".into(),
            owner: "chat".into(),
            lit: None,
        };
        let f = pick("2", PickKind::Files, "bot");
        assert_eq!(f.key(&row), "pick:2:chat");
        let on_task = Pick {
            target: "a".into(),
            ..f
        };
        assert_eq!(on_task.key(&row), "pick:2:a");
    }

    #[test]
    fn a_new_files_pick_opens_on_the_bot_and_a_diff_on_its_newest_task() {
        let tasks = [("a", "2026-11-01T10:00:00Z"), ("b", "2026-11-02T10:00:00Z")];
        assert_eq!(new_pick_target(PickKind::Files, "bot", &tasks), Some("bot"));
        assert_eq!(new_pick_target(PickKind::Files, "bot", &[]), Some("bot"));
        assert_eq!(new_pick_target(PickKind::Changes, "bot", &tasks), Some("b"));
        assert_eq!(new_pick_target(PickKind::Changes, "bot", &[]), None);
    }

    #[test]
    fn the_newest_session_is_the_one_last_active() {
        assert_eq!(newest_session(&[]), None);
        let all = [
            ("a", "2026-11-01T10:00:00Z"),
            ("b", "2026-11-02T10:00:00Z"),
            ("c", "2026-10-30T10:00:00Z"),
        ];
        assert_eq!(newest_session(&all), Some("b"));
    }
}

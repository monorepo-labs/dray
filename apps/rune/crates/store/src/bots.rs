//! Bots: their order across machines, their one conversation, and what a row
//! says of it (`bots.ts`).

use std::collections::HashMap;
use std::sync::LazyLock;

use dray_core::bots::{Bot, BotPreview};
use dray_core::store::SessionIndexItem;
use regex::Regex;
use serde_json::Value;

use crate::place::{LOCAL, server_of};
use crate::time::millis;
use crate::{Store, read, rows, space};

/// Bots as each machine last gave them, so one that drops keeps its own, drawn offline.
pub(crate) type Lists = HashMap<String, Vec<Bot>>;

/// `inOrder`: placed bots by their place, then the rest as listed. Stable, so a
/// tie or a new bot keeps the place it came in.
pub fn in_order(bots: &mut [Bot]) {
    bots.sort_by_key(|b| b.order.unwrap_or(i64::MAX));
}

/// Every bot's place once `id` sits at `to`.
pub fn places_after(list: &[Bot], id: &str, to: usize) -> Vec<(String, i64)> {
    let mut next: Vec<&str> = list.iter().map(|b| b.id.as_str()).filter(|b| *b != id).collect();
    next.insert(to.min(next.len()), id);
    next.iter().zip(0..).map(|(id, at)| (id.to_string(), at)).collect()
}

/// The bot `key` names, as `dray bot send` reads it: its id, else its name in
/// any case, where only one bot has it.
pub fn named<'a>(list: &'a [Bot], key: &str) -> Option<&'a Bot> {
    if let Some(bot) = list.iter().find(|b| b.id == key) {
        return Some(bot);
    }
    let name = key.trim().to_lowercase();
    let mut matches = list.iter().filter(|b| b.name.trim().to_lowercase() == name);
    matches.next().filter(|_| matches.next().is_none())
}

fn trimmed(path: &str) -> &str {
    path.trim_end_matches('/')
}

/// The bot whose folder `cwd` is, which is all that makes a session a bot's.
pub fn at<'a>(list: &'a [Bot], cwd: &str) -> Option<&'a Bot> {
    list.iter().find(|b| trimmed(&b.path) == trimmed(cwd))
}

/// The bot whose chat `session` is part of, or descends from. Bounded, so a
/// cycle costs a wrong answer and never a hung redraw.
pub fn owner<'a>(list: &'a [Bot], items: &[&SessionIndexItem], session: &str) -> Option<&'a Bot> {
    let find = |id: &str| items.iter().copied().find(|i| i.session_id == id);
    owner_by(list, find(session).filter(|_| !list.is_empty())?, find)
}

/// [`owner`], where the caller has a quicker way to `find` a session.
pub(crate) fn owner_by<'a, 'i>(
    list: &'a [Bot],
    item: &'i SessionIndexItem,
    find: impl Fn(&str) -> Option<&'i SessionIndexItem>,
) -> Option<&'a Bot> {
    let mut item = item;
    for _ in 0..8 {
        if let Some(bot) = at(list, &item.cwd) {
            return Some(bot);
        }
        // A settled parent is not held: the adoption bridges it.
        let up = item.parent_session_id.as_deref().and_then(&find);
        item = up.or_else(|| item.adopted_by.as_deref().and_then(&find))?;
    }
    None
}

/// Every session of the bot's one conversation, oldest first. An agent switch
/// starts a new one, so the chat the reader sees spans them all.
pub fn chat<'a>(items: &[&'a SessionIndexItem], bot: &Bot) -> Vec<&'a SessionIndexItem> {
    // A routine's run shares the folder and is never the conversation.
    let ours = |i: &&SessionIndexItem| !i.archived && i.routine_run.is_none() && trimmed(&i.cwd) == trimmed(&bot.path);
    let mut all: Vec<_> = items.iter().copied().filter(ours).collect();
    all.sort_by_key(|i| millis(&i.created));
    all
}

/// The session whose browser a bot chat's `session` uses: the chat's oldest,
/// since the pages outlive an agent switch. A bot's tasks have their own.
pub fn browser<'a>(list: &[Bot], items: &[&'a SessionIndexItem], session: &str) -> Option<&'a str> {
    let item = items.iter().find(|i| i.session_id == session)?;
    let first = *chat(items, at(list, &item.cwd)?).first()?;
    Some(&first.session_id)
}

/// The messages a bot's chat opens on before it has a session. A server from
/// before the greeting sends the welcome alone.
pub fn greeting(bot: &Bot) -> &[String] {
    if bot.greeting.is_empty() {
        bot.welcome.as_slice()
    } else {
        &bot.greeting
    }
}

/// One line of a reply for an inbox row: markdown marks and line breaks out.
pub fn preview_line(text: &str) -> String {
    static MARKS: LazyLock<[(Regex, &str); 5]> = LazyLock::new(|| {
        [
            (r"```[\s\S]*?```", " "),
            // By their line-start marks alone: `#908` mid-line is a PR.
            (r"(?m)^\s*(?:#{1,6}\s+|>\s?)+", ""),
            // Underscores stay: `parse_args` is a name, and agents bold with `*`.
            (r"[*`]+", ""),
            (r"\[([^\]]*)\]\([^)]*\)", "$1"),
            (r"\s+", " "),
        ]
        .map(|(find, put)| (Regex::new(find).expect("a fixed pattern"), put))
    });
    let mut line = text.to_string();
    for (find, put) in MARKS.iter() {
        line = find.replace_all(&line, *put).into_owned();
    }
    line.trim().to_string()
}

/// What a bot row's face carries in its corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Asking,
    Count(u32),
    /// Unread with no reply counted: a count's badge with no number read as an alert.
    Unread,
}

pub fn badge(asking: bool, unread: bool, replies: Option<u32>) -> Option<Badge> {
    match replies {
        _ if asking => Some(Badge::Asking),
        _ if !unread => None,
        Some(n) if n > 0 => Some(Badge::Count(n)),
        _ => Some(Badge::Unread),
    }
}

/// A bot a row can be handed to, and its machine where that is not the row's.
#[derive(Clone, Copy, Debug)]
pub struct AttachTarget<'a> {
    pub bot: &'a Bot,
    pub elsewhere: Option<&'a str>,
}

/// The bots `item` can be handed to, its own machine's first. None for a
/// settled row or a bot's own chat.
pub fn attach_targets<'a>(list: &'a [Bot], item: &SessionIndexItem) -> Vec<AttachTarget<'a>> {
    if item.archived || at(list, &item.cwd).is_some() {
        return Vec::new();
    }
    let home = server_of(&item.cwd);
    let mut targets: Vec<_> = list
        .iter()
        .map(|bot| AttachTarget {
            bot,
            elsewhere: Some(server_of(&bot.path)).filter(|s| *s != home),
        })
        .collect();
    targets.sort_by_key(|t| t.elsewhere.is_some());
    targets
}

/// A bot, its ongoing chat, and the chat's inbox row.
#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    pub bot: &'a Bot,
    pub session: Option<&'a SessionIndexItem>,
    pub preview: Option<&'a BotPreview>,
}

impl Store {
    pub fn bot_at(&self, cwd: &str) -> Option<&Bot> {
        at(&self.bots, cwd)
    }

    /// The bot's chat: its newest unsettled session that is no routine's run.
    pub fn bot_session(&self, bot: &Bot) -> Option<&SessionIndexItem> {
        self.bot_chat(bot).pop()
    }

    /// Every session of the bot's conversation, oldest first.
    pub fn bot_chat(&self, bot: &Bot) -> Vec<&SessionIndexItem> {
        chat(&self.sessions.iter().collect::<Vec<_>>(), bot)
    }

    /// The sessions the chat draws above `id`, oldest first. One not listed yet was
    /// just started, so all come before it; a settled chat is over and draws alone.
    pub fn earlier_chats(&self, id: &str) -> Vec<&str> {
        let own = self.session(id).filter(|i| !i.archived);
        let bot = own.and_then(|i| self.bot_at(&i.cwd));
        let chat = bot.map_or_else(Vec::new, |b| self.bot_chat(b));
        let ids = chat.into_iter().map(|i| i.session_id.as_str());
        ids.take_while(|i| *i != id).collect()
    }

    /// Whether bot `id` has a turn running, its chat's or a run of one of its
    /// routines', so it stays on the server it is on.
    pub fn bot_working(&self, id: &str) -> bool {
        let Some(bot) = self.bots.iter().find(|b| b.id == id) else {
            return false;
        };
        let at = |i: &&SessionIndexItem| !i.archived && trimmed(&i.cwd) == trimmed(&bot.path);
        self.sessions.iter().filter(at).any(|i| self.busy(&i.session_id))
    }

    /// The bot whose chat `session` is part of, or descends from.
    pub fn bot_of(&self, session: &str) -> Option<&Bot> {
        owner(&self.bots, &self.sessions.iter().collect::<Vec<_>>(), session)
    }

    /// The space `session` goes to with its bot: the one its bot is filed in,
    /// or `None` for one that goes by its project. A settled one counts too.
    pub fn home(&self, session: &str) -> Option<&str> {
        // Asked for each session at a time, and most readers file no bot.
        if !self.bots.iter().any(|b| space::of_bot(b).is_some()) {
            return None;
        }
        let bot = owner_by(&self.bots, self.session(session)?, |id| self.session(id))?;
        space::of_bot(bot)
    }

    /// [`Store::home`] of every session, for a caller that walks them all.
    pub fn homes(&self) -> HashMap<&str, &str> {
        let items: Vec<_> = self.sessions.iter().chain(self.settled.iter().flatten()).collect();
        space::homes(&self.bots, &items)
    }

    /// Which sessions `space` shows: a filed bot's go where the bot does, any
    /// other where its project does.
    pub fn shown_in<'a>(&'a self, space: Option<&'a str>) -> impl Fn(&SessionIndexItem) -> bool + 'a {
        let homes = self.homes();
        move |item| match homes.get(item.session_id.as_str()) {
            Some(own) => space.is_none_or(|s| s == *own),
            None => space::shows(&self.projects, space, &item.project_path),
        }
    }

    /// Files a bot under a space, or under none, on its own server.
    pub fn set_bot_space(&mut self, bot: &Bot, space: Option<&str>) {
        let server = server_of(&bot.path).to_string();
        let (id, space) = (bot.id.clone(), space.map(str::to_string));
        let args = serde_json::json!({ "id": id, "space": space });
        self.call_server(server.clone(), "set_bot_space", args, move |store, reply| match reply {
            Ok(_) => {
                let list = store.bot_lists.get_mut(&server);
                if let Some(bot) = list.and_then(|l| l.iter_mut().find(|b| b.id == id)) {
                    bot.space = space;
                }
                store.rebuild_bots();
            }
            Err(e) => store.say(e),
        });
    }

    /// The bots `server` keeps under one space moved to another, as it said it did.
    pub(crate) fn retag_bots_of(&mut self, server: &str, from: &str, to: Option<&str>) {
        let list = self.bot_lists.get_mut(server);
        for bot in list.into_iter().flatten() {
            if bot.takes_space && space::of_bot(bot) == Some(from) {
                bot.space = to.map(Into::into);
            }
        }
        self.rebuild_bots();
    }

    pub fn bot_entries(&self) -> Vec<Entry<'_>> {
        let entry = |bot| {
            let session = self.bot_session(bot);
            let preview = session.and_then(|s| self.previews.get(&s.session_id));
            Entry { bot, session, preview }
        };
        self.bots.iter().map(entry).collect()
    }

    pub fn land_bots(&mut self, reply: Value) {
        self.land_bots_of(LOCAL, reply);
    }

    /// One machine's bots, in the place of the ones it last gave.
    pub fn land_bots_of(&mut self, server: &str, reply: Value) {
        if let Some(bots) = rows("the bots", reply) {
            self.bot_lists.insert(server.into(), bots);
            self.rebuild_bots();
        }
    }

    /// A read of `server`'s bots failed. A server too old to have any says
    /// `unknown command`; a remote out of reach keeps what it last said.
    pub fn bots_refused(&mut self, server: &str, why: &str) {
        if server == LOCAL || why.contains("unknown command") {
            self.bot_lists.insert(server.into(), Vec::new());
            self.rebuild_bots();
        }
    }

    /// `kept` for a server that is down, unless it already gave some.
    pub fn stand_in_bots(&mut self, server: &str, kept: &[Bot]) {
        let given = self.bot_lists.entry(server.into()).or_default();
        if given.is_empty() {
            given.extend_from_slice(kept);
        }
    }

    /// The flat list again, from each shown machine's last answer. A remote
    /// turned off or removed takes its bots with it.
    pub fn rebuild_bots(&mut self) {
        let shown = self.servers.on();
        let all = std::iter::once(LOCAL).chain(shown.iter().map(String::as_str));
        self.bots = all.filter_map(|id| self.bot_lists.get(id)).flatten().cloned().collect();
        in_order(&mut self.bots);
        self.list_version += 1;
    }

    /// What each server has to be told for `bot` to sit at `to`, with the list
    /// here already moved.
    pub(crate) fn place_bot(&mut self, bot: &str, to: usize) -> Vec<(String, HashMap<String, i64>)> {
        let places: HashMap<String, i64> = places_after(&self.bots, bot, to).into_iter().collect();
        let mut writes = Vec::new();
        for (server, list) in &mut self.bot_lists {
            let mut moved = HashMap::new();
            for bot in list {
                let place = places.get(&bot.id).copied();
                if place.is_some() && bot.order != place {
                    bot.order = place;
                    moved.extend(place.map(|at| (bot.id.clone(), at)));
                }
            }
            if !moved.is_empty() {
                writes.push((server.clone(), moved));
            }
        }
        self.rebuild_bots();
        writes
    }

    pub fn land_previews(&mut self, reply: Value) {
        if let Some(previews) = read::<HashMap<String, BotPreview>>("the bots' previews", reply) {
            self.previews.extend(previews);
            self.list_version += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Badge::*;
    use super::*;
    use crate::fixture::session_json;
    use serde_json::json;

    fn bot(id: &str, name: &str, more: Value) -> Bot {
        let mut bot = json!({ "id": id, "name": name, "path": format!("/h/bots/{id}"), "created": "" });
        if let (Some(bot), Value::Object(more)) = (bot.as_object_mut(), more) {
            bot.extend(more);
        }
        serde_json::from_value(bot).expect("a bot")
    }

    fn ops() -> Bot {
        bot("b", "Ops", Value::Null)
    }

    fn item(id: &str, more: Value) -> SessionIndexItem {
        let mut row = session_json(id, id, "2026-11-01T00:00:00Z", json!({ "cwd": "/h/bots/b" }));
        if let (Some(row), Value::Object(more)) = (row.as_object_mut(), more) {
            row.extend(more);
        }
        serde_json::from_value(row).expect("an entry")
    }

    fn day(n: u32) -> Value {
        json!({ "created": format!("2026-11-{n:02}T00:00:00Z") })
    }

    fn ids<'a>(items: &[&'a SessionIndexItem]) -> Vec<&'a str> {
        items.iter().map(|i| i.session_id.as_str()).collect()
    }

    #[test]
    fn unread_replies_are_counted_and_none_counted_is_a_dot() {
        assert_eq!(badge(false, true, Some(3)), Some(Count(3)));
        assert_eq!(badge(false, true, Some(0)), Some(Unread));
        assert_eq!(badge(false, true, None), Some(Unread));
        assert_eq!(badge(true, true, Some(2)), Some(Asking));
        assert_eq!(badge(false, false, Some(2)), None);
    }

    #[test]
    fn a_chat_opens_on_the_greeting_else_an_older_servers_welcome() {
        let asks = ["Hi!", "What should I call you?"];
        assert_eq!(
            greeting(&bot("b", "Ops", json!({ "welcome": "old", "greeting": asks }))),
            asks
        );
        assert_eq!(greeting(&bot("b", "Ops", json!({ "welcome": "Hi Ada!" }))), ["Hi Ada!"]);
        assert!(greeting(&ops()).is_empty());
    }

    #[test]
    fn a_bot_is_named_by_id_or_by_a_name_only_it_has() {
        let named_as = |id, name| bot(id, name, Value::Null);
        let list = [
            ops(),
            named_as("r", "Research"),
            named_as("t1", "Twin"),
            named_as("t2", "twin"),
        ];
        let id = |key| named(&list, key).map(|b| b.id.as_str());
        assert_eq!(id("ops"), Some("b"));
        assert_eq!(id("r"), Some("r"));
        assert_eq!(id("nobody"), None);
        assert_eq!(id("Twin"), None);
    }

    #[test]
    fn a_bots_folder_matches_with_or_without_a_trailing_slash() {
        let list = [ops()];
        assert!(at(&list, "/h/bots/b/").is_some());
        assert!(at(&list, "/h/bots/bb").is_none());
    }

    #[test]
    fn a_reply_flattens_to_one_plain_line() {
        for (reply, line) in [
            (
                "**Done.** See [the PR](https://x/1).\n\n```sh\nls\n```\nNext?",
                "Done. See the PR. Next?",
            ),
            ("## Status\n> Opened #908.", "Status Opened #908."),
            ("#917 conflicts with main.", "#917 conflicts with main."),
            ("Both changed `parse_args`.", "Both changed parse_args."),
        ] {
            assert_eq!(preview_line(reply), line);
        }
    }

    #[test]
    fn a_bot_owns_its_chat_and_everything_under_it() {
        let items = [
            item("chat", Value::Null),
            item("child", json!({ "cwd": "/repo/wt", "parentSessionId": "chat" })),
            item("grand", json!({ "cwd": "/repo/wt2", "parentSessionId": "child" })),
            item("other", json!({ "cwd": "/repo" })),
            item(
                "sub",
                json!({ "cwd": "/repo/wt3", "parentSessionId": "settled", "adoptedBy": "chat" }),
            ),
            item("loop", json!({ "cwd": "/repo", "parentSessionId": "loop" })),
        ];
        let items: Vec<_> = items.iter().collect();
        let list = [ops()];
        let owned = |id| owner(&list, &items, id).is_some();
        assert!(owned("grand"));
        assert!(owned("sub"), "through the adoption");
        assert!(!owned("other"));
        assert!(!owned("loop"));
    }

    #[test]
    fn a_chats_browser_is_its_oldest_sessions_and_never_a_tasks() {
        let items = [
            item("chat", day(1)),
            item("switched", day(2)),
            item("task", json!({ "cwd": "/repo/wt", "parentSessionId": "switched" })),
            item("other", json!({ "cwd": "/repo" })),
        ];
        let items: Vec<_> = items.iter().collect();
        assert_eq!(browser(&[ops()], &items, "switched"), Some("chat"));
        assert_eq!(browser(&[ops()], &items, "task"), None);
        assert_eq!(browser(&[ops()], &items, "other"), None);
    }

    #[test]
    fn a_chat_is_every_unsettled_session_in_the_folder_oldest_first() {
        let mut settled = day(3);
        settled["archived"] = true.into();
        let mut run = day(4);
        run["routineRun"] = "r".into();
        let items = [
            item("codex", day(2)),
            item("claude", day(1)),
            item("settled", settled),
            item("run", run),
            item("elsewhere", json!({ "cwd": "/repo" })),
        ];
        let items: Vec<_> = items.iter().collect();
        assert_eq!(ids(&chat(&items, &ops())), ["claude", "codex"]);
    }

    #[test]
    fn placed_bots_lead_by_place_and_the_rest_keep_their_order() {
        let place = |id, order: Option<i64>| bot(id, id, json!({ "order": order }));
        let mut list = vec![
            place("new", None),
            place("b", Some(1)),
            place("old", None),
            place("a", Some(0)),
        ];
        in_order(&mut list);
        assert_eq!(
            list.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "new", "old"]
        );

        let list = ["a", "b", "c"].map(|id| place(id, None));
        let after = |id, to| {
            places_after(&list, id, to)
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        assert_eq!(after("c", 0), ["c", "a", "b"]);
        assert_eq!(after("a", 2), ["b", "c", "a"]);
    }

    #[test]
    fn a_row_is_offered_its_own_machines_bots_first() {
        let away = bot("far", "Far", json!({ "path": "dray://box/h/bots/far" }));
        let list = [away, ops()];
        let targets = |item: &SessionIndexItem| {
            let all = attach_targets(&list, item);
            all.iter()
                .map(|t| (t.bot.id.clone(), t.elsewhere.map(Into::into)))
                .collect::<Vec<(String, Option<String>)>>()
        };
        assert_eq!(
            targets(&item("task", json!({ "cwd": "/repo" }))),
            [("b".into(), None), ("far".into(), Some("box".into()))]
        );
        assert!(targets(&item("chat", Value::Null)).is_empty(), "a bot's own chat");
        assert!(targets(&item("old", json!({ "cwd": "/repo", "archived": true }))).is_empty());
    }
}

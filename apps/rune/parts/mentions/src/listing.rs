//! The reads behind the menus, kept in step with what is typed.
//!
//! React runs each as an effect on the values it depends on. Here [`sync`]
//! works those out and starts a read only where they moved, so it can be called
//! after anything.

use std::collections::HashMap;
use std::time::Duration;

use dray_core::harness::Harness;
use rune::Tx;
use serde::Deserialize;
use ui_base::{App, Page, Start, Typing, Value, error_text, json};
use ui_text::slash::SlashCommand;

use crate::menu::{self, Token};
use crate::owed::issues::{self, Query};
use crate::owed::tags::Tag;
use crate::owed::{tags, trackers};
use crate::{Composer, Held, later, repo_menu, round};

const FILES: usize = 25;
/// Between keystrokes, once there is a list to look at.
const FILES_DEBOUNCE: Duration = Duration::from_millis(60);

const KIND: &str = "ade.mentionKind";

pub type CommandsKey = (Harness, String);

/// What each agent publishes in each folder. A failed read is not kept, and
/// leaves its menu shut.
#[derive(Default)]
pub struct Commands(HashMap<CommandsKey, Vec<SlashCommand>>);

#[derive(Clone, Debug, Deserialize)]
pub struct FileRow {
    pub path: String,
    pub name: String,
    pub dir: String,
}

#[derive(Default)]
pub struct Files {
    pub rows: Vec<FileRow>,
    showing: bool,
    /// The folder and the query last asked for.
    asked: Option<(String, String)>,
    round: u64,
}

/// What `session`'s agent publishes, once it has answered.
pub fn commands<'a>(app: &'a App, at: &Composer) -> Option<(&'a [SlashCommand], Option<Harness>)> {
    let held = app.part::<Held>()?;
    let typing = &held.at(at)?.typing;
    let key = (typing.harness?, typing.cwd.clone()?);
    Some((held.commands.0.get(&key)?, typing.harness))
}

/// Whether the `#` menu lists pull requests. One choice for the whole app.
pub fn lists_prs(app: &App) -> bool {
    app.prefs.str(KIND) == Some("prs")
}

pub fn set_lists_prs(app: &mut App, prs: bool, tx: &mut Tx) {
    if lists_prs(app) == prs {
        return;
    }
    app.prefs.set(KIND, if prs { "prs" } else { "issues" });
    if let Some(at) = app.part_mut::<Held>().last.clone() {
        menu::set_active(app, &at, 0, tx);
    }
    sync_all(app, tx);
}

/// The folder, where it is a bot's.
pub fn bots_folder<'a>(app: &App, typing: &'a Typing) -> Option<&'a str> {
    let cwd = typing.cwd.as_deref()?;
    app.store.bot_at(cwd).map(|_| cwd)
}

/// A composer's text or caret moved, or it came on screen.
pub fn typed(app: &mut App, typing: Typing, tx: &mut Tx) {
    let at = typing.session.clone();
    let token = menu::token(&typing.text, typing.caret);
    // Only an open `#` list marks what the text already holds.
    let tags = match &token {
        Some(Token::Issue(_)) => tagged(app, &typing.text),
        _ => Vec::new(),
    };
    let held = app.part_mut::<Held>();
    if held.last.as_ref() != Some(&at) {
        let left: Vec<_> = held.composers.drain().filter_map(|(_, t)| t.watching).collect();
        held.last = Some(at.clone());
        left.iter().for_each(|key| ui_prs::unmention(app, key));
    }

    let typed = app.part_mut::<Held>().typed(&at);
    let slash = |t: &Option<Token>| match t {
        Some(Token::Slash(span)) => Some(span.start),
        _ => None,
    };
    if token.is_none() || slash(&token) != slash(&typed.token) {
        typed.dismissed = false;
    }
    let query = |t: &Option<Token>| t.as_ref().map(|t| (std::mem::discriminant(t), t.query().to_string()));
    let fresh = query(&token) != query(&typed.token);
    typed.tags = tags;
    typed.typing = typing;
    typed.token = token;
    if fresh {
        menu::set_active(app, &at, 0, tx);
    }
    probe(app, &at);
    warm(app, &at);
    sync(app, &at, tx);
}

fn tagged(app: &App, text: &str) -> Vec<Tag> {
    let bot = |id: &str| app.store.bots.iter().any(|b| b.id == id);
    let held = app.part::<Held>();
    let installed = |id: &str| held.is_some_and(|h| h.trackers.plugin(id).is_some());
    tags::issue_tags(text, &bot, &installed)
}

fn probe(app: &mut App, at: &Composer) {
    let held = app.part_mut::<Held>();
    let typed = held.typed(at);
    let key = typed.typing.harness.zip(typed.typing.cwd.clone());
    if typed.asked_commands == key {
        return;
    }
    typed.asked_commands = key.clone();
    let Some(key) = key.filter(|k| !held.commands.0.contains_key(k)) else {
        return;
    };
    let args = json!({ "cwd": key.1, "harness": key.0 });
    app.call("list_slash_commands", args, move |app, reply, _| {
        match reply.map(serde_json::from_value) {
            Ok(Ok(list)) => drop(app.part_mut::<Held>().commands.0.insert(key, list)),
            Ok(Err(e)) => log::warn!("the slash commands: {e}"),
            Err(e) => log::warn!("could not list slash commands: {}", error_text(&e)),
        }
    });
}

/// Has the server index the folder before the first `@`.
fn warm(app: &mut App, at: &Composer) {
    let typing = &app.part_mut::<Held>().typed(at).typing;
    let cwd = typing.cwd.clone().filter(|cwd| app.store.bot_at(cwd).is_none());
    let typed = app.part_mut::<Held>().typed(at);
    if typed.warmed == cwd {
        return;
    }
    typed.warmed = cwd.clone();
    if let Some(cwd) = cwd {
        app.call("warm_file_index", json!({ "cwd": cwd }), |_, reply, _| {
            if let Err(e) = reply {
                log::warn!("could not index a folder: {}", error_text(&e));
            }
        });
    }
}

pub fn sync_all(app: &mut App, tx: &mut Tx) {
    let all: Vec<Composer> = app.part_mut::<Held>().composers.keys().cloned().collect();
    all.iter().for_each(|at| sync(app, at, tx));
}

/// Starts or stops one composer's reads to match its token.
pub fn sync(app: &mut App, at: &Composer, _tx: &mut Tx) {
    let typed = app.part_mut::<Held>().typed(at);
    let (typing, token, dismissed) = (typed.typing.clone(), typed.token.clone(), typed.dismissed);
    let bot = bots_folder(app, &typing).map(String::from);

    let files = match &token {
        Some(Token::Mention(span)) if bot.is_none() => typing.cwd.clone().zip(Some(span.query.clone())),
        _ => None,
    };
    search_files(app, at, files);

    let query = match &token {
        Some(Token::Issue(span)) => Some(span.query.clone()),
        _ => None,
    };
    if let Some(folder) = &bot {
        ask_bot_repos(app, at, folder, query.is_some());
    }
    let prs = lists_prs(app);

    let issues = query.clone().filter(|_| !prs).map(|text| {
        let trackers = &app.part::<Held>().expect("made above").trackers;
        let tracker = trackers.effective(trackers::pick(app));
        let scope = trackers.scope(&tracker).to_string();
        let repo = match tracker == "github" {
            true => repo(app, &typing).ok_or_else(|| tracker.clone())?,
            false => None,
        };
        Ok(Query {
            text,
            tracker,
            scope,
            repo,
        })
    });
    issues::search(app, at, issues);

    let slug = match query.is_some() && prs && !dismissed {
        true => repo(app, &typing).flatten(),
        false => None,
    };
    watch_prs(app, at, slug);
    repo_menu::follow(app, at);
}

fn search_files(app: &mut App, at: &Composer, asked: Option<(String, String)>) {
    let files = &mut app.part_mut::<Held>().typed(at).files;
    if files.asked == asked {
        return;
    }
    files.asked = asked.clone();
    let round = round();
    files.round = round;
    let Some((cwd, query)) = asked else {
        files.rows.clear();
        files.showing = false;
        return;
    };
    let (wait, at) = (files.showing, at.clone());
    let run = move |app: &mut App, _: &mut Tx| {
        if app.part_mut::<Held>().typed(&at).files.round != round {
            return;
        }
        let args = json!({ "cwd": cwd, "query": query, "limit": FILES });
        app.call("search_files", args, move |app, reply, _| {
            land_files(app, &at, round, reply);
        });
    };
    if wait {
        later(app, FILES_DEBOUNCE, run);
    } else {
        run(app, &mut Tx::default());
    }
}

fn land_files(app: &mut App, at: &Composer, round: u64, reply: ui_base::Reply) {
    let files = &mut app.part_mut::<Held>().typed(at).files;
    if files.round != round {
        return;
    }
    match reply.map(serde_json::from_value) {
        Ok(Ok(rows)) => {
            files.rows = rows;
            files.showing = true;
        }
        Ok(Err(e)) => log::warn!("the files found: {e}"),
        Err(e) => log::warn!("could not search files: {}", error_text(&e)),
    }
}

/// The repository a `#` lists: the folder's own, or a bot's pick, since its
/// folder has no remote. `None` while it is being asked for.
pub fn repo(app: &mut App, typing: &Typing) -> Option<Option<String>> {
    let Some(cwd) = typing.cwd.clone() else {
        return Some(None);
    };
    if bots_folder(app, typing).is_some() {
        return repo_menu::picked(app, &cwd);
    }
    let held = app.part_mut::<Held>();
    if let Some(known) = held.repos.get(&cwd) {
        return Some(known.clone());
    }
    if held.asking_repos.insert(cwd.clone()) {
        app.call("github_repo", json!({ "cwd": cwd }), move |app, reply, tx| {
            let repo = reply.ok().and_then(|r| r.as_str().map(String::from));
            let held = app.part_mut::<Held>();
            held.asking_repos.remove(&cwd);
            held.repos.insert(cwd, repo);
            sync_all(app, tx);
        });
    }
    app.part::<Held>()?.repos.get(typing.cwd.as_ref()?).cloned()
}

/// Reads which repositories there are each time a bot's `#` opens.
fn ask_bot_repos(app: &mut App, at: &Composer, folder: &str, open: bool) {
    let asked = &mut app.part_mut::<Held>().typed(at).asked_repos;
    if asked.as_deref() == open.then_some(folder) {
        return;
    }
    *asked = open.then(|| folder.to_string());
    if !open {
        return;
    }
    let args = json!({ "tracker": "github", "repo": null });
    app.call("list_issue_filters", args, |app, reply, tx| {
        let ids = |filters: Value| -> Vec<String> {
            let teams = filters["teams"].as_array().cloned().unwrap_or_default();
            teams
                .iter()
                .filter_map(|t| t["id"].as_str().map(String::from))
                .collect()
        };
        let held = app.part_mut::<Held>();
        match reply {
            Ok(filters) => held.bot_repos = Some(ids(filters)),
            Err(_) => drop(held.bot_repos.get_or_insert_default()),
        }
        sync_all(app, tx);
    });
}

fn watch_prs(app: &mut App, at: &Composer, slug: Option<String>) {
    let key = slug.as_deref().map(ui_prs::slug_key);
    let watching = &mut app.part_mut::<Held>().typed(at).watching;
    if *watching == key {
        return;
    }
    let left = std::mem::replace(watching, key.clone());
    if let Some(left) = left {
        ui_prs::unmention(app, &left);
    }
    if let Some(key) = key {
        ui_prs::mention(app, &key);
    }
}

/// Nothing says when a composer leaves the screen, so a read landing is where
/// its polling stops. Coming back types again, which starts another.
pub fn rest(app: &mut App) {
    let Some(at) = app.part_mut::<Held>().last.clone() else {
        return;
    };
    if !on_screen(app, &at) {
        watch_prs(app, &at, None);
    }
}

/// Whether the reader can see that composer.
pub fn on_screen(app: &App, at: &Composer) -> bool {
    match app.nav.page {
        Page::Task => at.is_some() && app.nav.session == *at,
        Page::NewTask => app.part::<Start>().and_then(Start::composer_key) == *at,
        _ => false,
    }
}

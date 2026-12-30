//! What the open menu holds, and what a pick writes. Drawing and keys both read
//! [`open`], so they can't disagree about which row is which.

use std::collections::HashSet;

use dray_core::bots::Bot;
use dray_core::github::PrMark;
use dray_core::issues::Issue;
use dray_core::store::SessionIndexItem;
use rune::Tx;
use ui_base::{Action, App, Typing, taggable};
use ui_prs::PrUnavailable;
use ui_text::mention::{apply_mention, mention_span};
use ui_text::pr_mention::{filter_prs, pr_empty_note, pr_identifier};
use ui_text::session_tag::{apply_bot, apply_session, filter_sessions, session_span};
use ui_text::slash::{self, CommandGroup, slash_span};
use ui_text::{Edited, Span};

use crate::listing::{self, FileRow};
use crate::owed::{tags, trackers};
use crate::{Composer, Held, recent, repo_menu};

/// The token the caret is in. It can only be in one.
#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Mention(Span),
    Issue(Span),
    Session(Span),
    Slash(Span),
}

impl Token {
    pub fn query(&self) -> &str {
        match self {
            Token::Mention(span) | Token::Issue(span) | Token::Session(span) | Token::Slash(span) => &span.query,
        }
    }
}

pub fn token(text: &str, caret: usize) -> Option<Token> {
    mention_span(text, caret)
        .map(Token::Mention)
        .or_else(|| tags::issue_span(text, caret).map(Token::Issue))
        .or_else(|| session_span(text, caret).map(Token::Session))
        .or_else(|| slash_span(text, caret).map(Token::Slash))
}

pub enum Rows<'a> {
    Commands(Vec<CommandGroup<'a>>),
    Files(&'a [FileRow]),
    Bots(Vec<&'a Bot>),
    Tasks {
        rows: Vec<&'a SessionIndexItem>,
        /// In a bot's chat, where each task goes by its face.
        faces: bool,
    },
    Issues(&'a [Issue]),
    /// Each with the identifier its tag carries.
    Prs(Vec<(&'a PrMark, String)>),
}

impl Rows<'_> {
    pub fn len(&self) -> usize {
        match self {
            Rows::Commands(groups) => groups.iter().map(|g| g.items.len()).sum(),
            Rows::Files(rows) => rows.len(),
            Rows::Bots(rows) => rows.len(),
            Rows::Tasks { rows, .. } => rows.len(),
            Rows::Issues(rows) => rows.len(),
            Rows::Prs(rows) => rows.len(),
        }
    }
}

pub struct Menu<'a> {
    pub rows: Rows<'a>,
    pub active: usize,
    pub loading: bool,
    /// What it says with no rows and none coming.
    pub note: Option<&'static str>,
}

/// The menu over that composer, or `None` where there is nothing to show.
pub fn open<'a>(app: &'a App, at: &Composer) -> Option<Menu<'a>> {
    let typed = app.part::<Held>()?.at(at)?;
    let typing = &typed.typing;
    let token = typed.token.as_ref().filter(|_| !typed.dismissed)?;
    let bot = listing::bots_folder(app, typing);
    let mut loading = false;
    let (rows, note) = match token {
        Token::Mention(span) => match bot {
            Some(folder) => bots(app, folder, &span.query),
            None => (Rows::Files(&typed.files.rows), None),
        },
        Token::Issue(span) if listing::lists_prs(app) => {
            let (rows, note) = pulls(app, typing, &span.query);
            loading = note.is_none() && rows.len() == 0;
            (rows, note)
        }
        Token::Issue(_) => {
            loading = typed.issues.loading;
            let none = bot.is_some_and(|folder| repo_menu::picked(app, folder) == Some(None));
            let trackers = &app.part::<Held>()?.trackers;
            let github = trackers.effective(trackers::pick(app)) == "github";
            let note = typed.issues.note().map(|n| if none && github { NO_REPOS } else { n });
            (Rows::Issues(&typed.issues.rows), note)
        }
        Token::Session(span) => {
            let all = taggable(app, typing.session.as_deref(), typing.cwd.as_deref());
            let own = typing.session.as_deref();
            let rows = filter_sessions(all.iter().copied(), own, &span.query);
            let alone = filter_sessions(all, own, "").is_empty();
            let faces = bot.is_some();
            let note = alone.then_some("No other tasks in this project");
            (Rows::Tasks { rows, faces }, note)
        }
        Token::Slash(span) => commands(app, at, span)?,
    };
    let len = rows.len();
    (len > 0 || loading || note.is_some()).then(|| Menu {
        active: typed.active.min(len.saturating_sub(1)),
        rows,
        loading,
        note,
    })
}

const NO_REPOS: &str = "No attached project is on GitHub.";

type Listed<'a> = (Rows<'a>, Option<&'static str>);

fn bots<'a>(app: &'a App, folder: &str, query: &str) -> Listed<'a> {
    let own = app.store.bot_at(folder).map(|b| &b.id);
    let others: Vec<_> = app.bots_here().into_iter().filter(|b| Some(&b.id) != own).collect();
    let note = others.is_empty().then_some("No other bots");
    let needle = query.to_lowercase();
    let holds = |b: &&Bot| b.name.to_lowercase().contains(&needle);
    (Rows::Bots(others.into_iter().filter(holds).collect()), note)
}

/// With nothing typed this is browsing, so the list is grouped. A query is
/// searching, where headings would only stand between matches.
fn commands<'a>(app: &'a App, at: &Composer, span: &Span) -> Option<Listed<'a>> {
    let (all, harness) = listing::commands(app, at)?;
    let text = &app.part::<Held>()?.at(at)?.typing.text;
    // The send trims, so a command after blank lines alone still opens the prompt.
    let mid_text = !text[..span.start].trim().is_empty();
    let offered = match mid_text {
        true => slash::inline_commands(all, harness),
        false => all.iter().collect(),
    };
    let groups = if span.query.is_empty() {
        slash::group_commands(&offered, &recent::list(app))
    } else {
        let items = slash::filter_commands(offered, &span.query, mid_text);
        vec![CommandGroup { label: None, items }]
    };
    let note = (!mid_text && all.is_empty()).then_some("This agent publishes no slash commands");
    Some((Rows::Commands(groups), note))
}

fn pulls<'a>(app: &'a App, typing: &Typing, query: &str) -> Listed<'a> {
    let none = (Rows::Prs(Vec::new()), None);
    let Some(held) = app.part::<Held>() else { return none };
    let bot = listing::bots_folder(app, typing);
    let repo = match (bot, &typing.cwd) {
        (Some(folder), _) => repo_menu::picked(app, folder),
        (None, Some(cwd)) => held.repos.get(cwd).cloned(),
        (None, None) => Some(None),
    };
    let Some(repo) = repo else { return none };
    let Some(slug) = repo else {
        let note = match bot {
            Some(_) => NO_REPOS,
            None => pr_empty_note(None, query, None),
        };
        return (none.0, Some(note));
    };
    let marks = ui_prs::mentions(app, &ui_prs::slug_key(&slug));
    if marks.loading {
        return none;
    }
    let rows: Vec<_> = filter_prs(marks.prs, query)
        .into_iter()
        .filter_map(|pr| Some((pr, pr_identifier(pr)?)))
        .collect();
    let note = || pr_empty_note(Some(&slug), query, marks.error.map(kind));
    let note = rows.is_empty().then(note);
    (Rows::Prs(rows), note)
}

/// The server's word for why a read failed, which is what the note goes by.
fn kind(error: &PrUnavailable) -> &'static str {
    match error {
        PrUnavailable::NoCli => "no_cli",
        PrUnavailable::NotAuthenticated => "not_authenticated",
        PrUnavailable::NoRemote => "no_remote",
        PrUnavailable::NoGlab => "no_glab",
        PrUnavailable::GlabNotAuthenticated(_) => "glab_not_authenticated",
        PrUnavailable::Other(_) => "other",
    }
}

/// The identifiers tagged in the prompt, bar the one being typed: that is the
/// query, not a pick.
pub fn tagged(app: &App, at: &Composer) -> HashSet<String> {
    let typed = app.part::<Held>().and_then(|h| h.at(at));
    let own = typed.and_then(|t| match &t.token {
        Some(Token::Issue(span)) => Some(span.start),
        _ => None,
    });
    let tags = typed.into_iter().flat_map(|t| &t.tags);
    tags.filter(|t| Some(t.start) != own)
        .map(|t| t.identifier.clone())
        .collect()
}

/// Lights row `index`, and scrolls the menu, and nothing around it, to show it.
pub fn set_active(app: &mut App, at: &Composer, index: usize, tx: &mut Tx) {
    let typed = app.part_mut::<Held>().typed(at);
    if typed.active != index {
        typed.active = index;
        tx.scroll_into_view_in(list_key(at), row_key(at, index));
    }
}

pub fn list_key(at: &Composer) -> String {
    format!("mentions/{}/list", at.as_deref().unwrap_or("new"))
}

pub fn row_key(at: &Composer, index: usize) -> String {
    format!("{}/{index}", list_key(at))
}

/// Writes row `index` into the composer. `keep_open` leaves the `#` token, so
/// the list stays up for another.
pub fn pick(app: &mut App, at: &Composer, index: usize, keep_open: bool, tx: &mut Tx) {
    let Some(Edited { text, caret }) = written(app, at, index, keep_open) else {
        return;
    };
    if let Some((identifier, title)) = named(app, at, index) {
        tags::remember_title(&identifier, &title);
        // The composer colours a tag up to where its title ends.
        ui_issues::remember_title(app, &identifier, &title);
    }
    let mut typing = app.part_mut::<Held>().typed(at).typing.clone();
    let session = at.clone();
    app.act(
        Action::Compose {
            session,
            text: text.clone(),
            caret,
        },
        tx,
    );
    (typing.text, typing.caret) = (text, caret);
    listing::typed(app, typing, tx);
}

/// The issue or pull request row `index` tags, and its title.
fn named(app: &App, at: &Composer, index: usize) -> Option<(String, String)> {
    match open(app, at)?.rows {
        Rows::Issues(rows) => rows.get(index).map(|i| (i.identifier.clone(), i.title.clone())),
        Rows::Prs(rows) => rows.get(index).map(|(pr, id)| {
            let title = pr.listing.as_ref().map(|l| l.title.clone());
            (id.clone(), title.unwrap_or_default())
        }),
        _ => None,
    }
}

fn written(app: &App, at: &Composer, index: usize, keep_open: bool) -> Option<Edited> {
    let menu = open(app, at)?;
    let typed = app.part::<Held>()?.at(at)?;
    let (text, caret) = (&typed.typing.text, typed.typing.caret);
    match (typed.token.as_ref()?, menu.rows) {
        (Token::Slash(span), Rows::Commands(groups)) => {
            let command = groups.iter().flat_map(|g| &g.items).nth(index)?;
            Some(slash::apply_command(text, span, &command.name))
        }
        (Token::Mention(span), Rows::Files(rows)) => Some(apply_mention(text, span, &rows.get(index)?.path)),
        (Token::Mention(span), Rows::Bots(rows)) => {
            let bot = rows.get(index)?;
            Some(apply_bot(text, span, &bot.name, &bot.id))
        }
        (Token::Session(span), Rows::Tasks { rows, .. }) => {
            let task = rows.get(index)?;
            Some(apply_session(text, span, &task.title, &task.session_id))
        }
        (Token::Issue(span), rows) => {
            let (identifier, title) = match &rows {
                Rows::Issues(rows) => rows.get(index).map(|i| (&i.identifier, i.title.as_str()))?,
                Rows::Prs(rows) => rows
                    .get(index)
                    .map(|(pr, id)| (id, pr.listing.as_ref().map_or("", |l| &l.title)))?,
                _ => return None,
            };
            let wanted = identifier.to_lowercase();
            let mut placed = typed
                .tags
                .iter()
                .filter(|t| t.identifier == wanted && t.start != span.start)
                .peekable();
            if placed.peek().is_none() {
                return Some(match keep_open {
                    true => tags::insert_issue(text, span, caret, identifier, title),
                    false => tags::apply_issue(text, span, identifier, title),
                });
            }
            // A second pick takes the tag back out, last one first so the
            // earlier ones stay where they were.
            let mut next = Edited {
                text: text.clone(),
                caret,
            };
            for tag in placed.rev() {
                next = tags::cut_range(&next.text, next.caret, tag.start, tag.end);
            }
            if let Some(token) = tags::issue_span(&next.text, next.caret).filter(|_| !keep_open) {
                next = tags::cut_range(&next.text, next.caret, token.start, token.end);
            }
            Some(next)
        }
        _ => None,
    }
}

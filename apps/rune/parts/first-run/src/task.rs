//! What the bot should start on, from the project the reader was last in
//! (`FirstTask.tsx`). Esc skips it.

use rune::text::{RichLayoutOptions, measure_with};
use rune::{Color, El, Icon, Key, ScrollSpec, TextDecoration, Tx, col, el, icon, row, text};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use ui_base::dray_core::analytics::OnboardingStep;
use ui_base::dray_core::projects::GithubRepo;
use ui_base::onboarding::DrayBotAsk;
use ui_base::store::LOCAL;
use ui_base::{App, Detail, Outcome, Reply, Report, Value, json, type_};

use crate::flow;
use crate::page::{FADE, RISE, body, button, face, headline_type, hint, hints, line, rise, step, white, width};

/// A project the reader may have been working on: an attached one, or a GitHub
/// repo, which may have a copy here.
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    name: String,
    slug: Option<String>,
    path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Lead {
    /// An issue's or a pull request's own.
    Number(String),
    Spark,
    Pencil,
}

/// One thing to start on, as a row draws it and as the bot is told it.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    lead: Lead,
    title: String,
    meta: String,
    prompt: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Rows {
    issues: Vec<Row>,
    prs: Vec<Row>,
    ideas: Vec<Row>,
}

impl Rows {
    fn all(&self) -> impl Iterator<Item = &Row> {
        self.issues.iter().chain(&self.prs).chain(&self.ideas)
    }

    /// The reader's own words are the last row, always there.
    fn len(&self) -> usize {
        self.all().count() + 1
    }
}

/// What was picked: a prompt, or none for the reader's own words.
pub struct Pick {
    prompt: Option<String>,
    repo: Option<Repo>,
}

#[derive(Default)]
pub struct Task {
    repos: Option<Vec<Repo>>,
    repo: Option<Repo>,
    rows: Option<Rows>,
    /// The issues and the pull requests as they land, apart, until both have.
    landing: (Option<Vec<Row>>, Option<Vec<Row>>),
    /// Which reading of a repo this is: one left behind lands nowhere.
    reading: u64,
    /// When what lies under the headline last came up. `None` before its first frame.
    since: Option<f64>,
    at: usize,
    switching: bool,
    /// The pointer is on the project's name.
    over: bool,
    /// The bot is being told, and the flow ends once it is.
    leaving: bool,
}

#[derive(Deserialize)]
struct Issue {
    identifier: String,
    title: String,
}

#[derive(Deserialize)]
struct Idea {
    title: String,
    detail: String,
    at: Option<i64>,
    prompt: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    path: String,
    name: String,
    #[serde(default)]
    remote: Option<String>,
    last_selected: String,
}

fn list<T: DeserializeOwned>(reply: Reply) -> Vec<T> {
    let items = reply.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    items
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect()
}

/// Attached projects, the one last picked first.
fn projects(reply: Reply) -> Vec<Repo> {
    let mut projects: Vec<Project> = list(reply);
    projects.sort_by(|a, b| b.last_selected.cmp(&a.last_selected));
    let repo = |p: Project| Repo {
        slug: p.remote.and_then(|r| r.strip_prefix("github.com/").map(str::to_string)),
        name: p.name,
        path: Some(p.path),
    };
    projects.into_iter().map(repo).collect()
}

/// `repos` followed by the reader's GitHub repos it lacks, newest push first.
fn with_github(mut repos: Vec<Repo>, github: Vec<GithubRepo>) -> Vec<Repo> {
    for g in github {
        let same = |r: &Repo| r.slug.as_ref().is_some_and(|s| s.eq_ignore_ascii_case(&g.slug));
        if !repos.iter().any(same) {
            repos.push(Repo {
                name: g.slug.split('/').nth(1).unwrap_or(&g.slug).to_string(),
                slug: Some(g.slug),
                path: g.path,
            });
        }
    }
    repos
}

/// " (checked out at …)", where the reader has it here.
fn checked_out(repo: &Repo) -> String {
    let path = repo.path.as_ref();
    path.map_or_else(String::new, |path| format!(" (checked out at {path})"))
}

/// One line each, as the reader's own bubble draws it. `owner/repo#N` because
/// two owners can share a repo name, and the checkout where there is one.
fn issue_rows(repo: &Repo, slug: &str, issues: Vec<Issue>) -> Vec<Row> {
    let row = |i: Issue| {
        let number = &i.identifier[i.identifier.rfind('#').unwrap_or_default()..];
        Row {
            prompt: format!("Start on {slug}{number}{}: {}", checked_out(repo), i.title),
            lead: Lead::Number(number.into()),
            title: i.title,
            meta: String::new(),
        }
    };
    issues.into_iter().take(3).map(row).collect()
}

fn pull_rows(repo: &Repo, slug: &str, search: &Value) -> Vec<Row> {
    let pulls = search["prs"].as_array().into_iter().flatten();
    let own =
        |p: &&Value| p["repo"].as_str().is_some_and(|r| r.eq_ignore_ascii_case(slug)) && p["mark"]["state"] == "OPEN";
    let row = |p: &Value| {
        let mark = &p["mark"];
        let title = mark["listing"]["title"].as_str().or(mark["headRefName"].as_str());
        let title = title.unwrap_or_default().to_string();
        let number = &mark["number"];
        Row {
            lead: Lead::Number(format!("#{number}")),
            prompt: format!("Pick up {slug}#{number}{}: {title}", checked_out(repo)),
            title,
            meta: String::new(),
        }
    };
    pulls.filter(own).take(2).map(row).collect()
}

fn idea_rows(repo: &Repo, path: &str, ideas: Vec<Idea>, now: i64) -> Vec<Row> {
    let row = |s: Idea| Row {
        lead: Lead::Spark,
        // A 0 is no time at all, as React's truthiness has it.
        meta: match s.at.filter(|at| *at != 0) {
            Some(at) => format!("{} · {}", s.detail, idea_age(at, now)),
            None => s.detail,
        },
        prompt: format!("{} It's in {}, at {path}.", s.prompt, repo.name),
        title: s.title,
    };
    ideas.into_iter().map(row).collect()
}

/// A suggestion's age, "yesterday" for a day.
fn idea_age(at: i64, now: i64) -> String {
    let minutes = ((now - at * 1000).div_euclid(60_000)).max(1);
    match (minutes, minutes / 60) {
        (m, 0) => format!("{m}m"),
        (_, h) if h < 24 => format!("{h}h"),
        (_, h) if h < 48 => "yesterday".into(),
        (_, h) => format!("{}d", h / 24),
    }
}

fn task(app: &mut App) -> &mut Task {
    &mut flow::flow(app).task
}

fn ask(app: &mut App, cmd: &str, args: Value, land: impl FnOnce(&mut App, Reply) + Send + 'static) {
    let run = flow::flow(app).run;
    app.call_to(Some(LOCAL), cmd, args, move |app, reply, _| {
        if flow::still(app, run).is_some() {
            land(app, reply);
        }
    });
}

/// The step has come up. An attached project shows at once; listing GitHub repos
/// takes seconds and only decides the page when nothing is attached.
pub fn open(app: &mut App) {
    *task(app) = Task::default();
    ask(app, "list_projects", json!({}), |app, reply| {
        let attached = projects(reply);
        let first = attached.first().cloned();
        if first.is_some() {
            task(app).repos = Some(attached.clone());
            look_in(app, first.clone());
        }
        ask(app, "github_repos", json!({}), move |app, reply| {
            let repos = with_github(attached, list(reply));
            let newest = repos.first().cloned();
            task(app).repos = Some(repos);
            if first.is_some() {
                return;
            }
            if newest.is_none() {
                land(app, Rows::default());
            }
            look_in(app, newest);
        });
    });
}

/// Reads what to start on in `repo`: its open issues and the reader's open pull
/// requests there, or failing both, suggestions read off its checkout.
fn look_in(app: &mut App, repo: Option<Repo>) {
    let Some(repo) = repo else { return };
    let it = task(app);
    // The words "Looking…" were up already, and only gain a name.
    if it.rows.take().is_some() {
        it.since = None;
    }
    it.reading += 1;
    (it.repo, it.landing, it.at) = (Some(repo.clone()), (None, None), 0);
    let reading = it.reading;
    let Some(slug) = repo.slug.clone() else {
        return suggest(app, repo, reading);
    };
    let query = json!({
        "query": { "tracker": "github", "teamId": slug, "scope": "all", "settled": false },
        "limit": 3,
    });
    let (at, of) = (repo.clone(), slug.clone());
    ask(app, "list_issues", query, move |app, reply| {
        if task(app).reading == reading {
            task(app).landing.0 = Some(issue_rows(&at, &of, list(reply)));
            settle(app, at, reading);
        }
    });
    let args = json!({ "owner": null, "org": null, "filter": "author" });
    ask(app, "pr_search", args, move |app, reply| {
        if task(app).reading == reading {
            task(app).landing.1 = Some(pull_rows(&repo, &slug, &reply.unwrap_or_default()));
            settle(app, repo, reading);
        }
    });
}

fn settle(app: &mut App, repo: Repo, reading: u64) {
    let it = task(app);
    let (Some(issues), Some(prs)) = (&it.landing.0, &it.landing.1) else {
        return;
    };
    if issues.is_empty() && prs.is_empty() {
        return suggest(app, repo, reading);
    }
    let rows = Rows {
        issues: issues.clone(),
        prs: prs.clone(),
        ideas: Vec::new(),
    };
    land(app, rows);
}

fn suggest(app: &mut App, repo: Repo, reading: u64) {
    let Some(path) = repo.path.clone() else {
        return land(app, Rows::default());
    };
    ask(app, "work_suggestions", json!({ "cwd": path }), move |app, reply| {
        if task(app).reading == reading {
            let ideas = idea_rows(&repo, &path, list(reply), app.now);
            land(
                app,
                Rows {
                    ideas,
                    ..Rows::default()
                },
            );
        }
    });
}

fn land(app: &mut App, rows: Rows) {
    let it = task(app);
    (it.rows, it.since) = (Some(rows), None);
}

/// Moves on to `clock`. Answers whether anything moved.
pub fn frame(it: &mut Task, clock: f64, was: f64) -> bool {
    let since = *it.since.get_or_insert(clock);
    since == clock || was - since < f64::from(RISE)
}

fn walk(app: &mut App, by: i64) {
    let it = task(app);
    if let Some(n) = it.rows.as_ref().map(Rows::len) {
        it.at = (it.at as i64 + by).rem_euclid(n as i64) as usize;
    }
}

fn start_at(app: &mut App, tx: &mut Tx) {
    let at = task(app).at;
    start(app, at, tx);
}

fn start(app: &mut App, i: usize, tx: &mut Tx) {
    let it = task(app);
    let Some(rows) = it.rows.as_ref().filter(|rows| i < rows.len()) else {
        return;
    };
    let pick = Pick {
        prompt: rows.all().nth(i).map(|row| row.prompt.clone()),
        repo: it.repo.clone(),
    };
    started(app, Some(pick), tx);
}

fn skip(app: &mut App, tx: &mut Tx) {
    started(app, None, tx);
}

/// The last page is done, with what was picked on it: the bot greets the reader,
/// then the flow ends in its chat.
pub fn started(app: &mut App, pick: Option<Pick>, tx: &mut Tx) {
    let flow = flow::flow(app);
    if std::mem::replace(&mut flow.task.leaving, true) {
        return;
    }
    let (run, agent) = (flow.run, flow.agent.clone());
    let (bot, reader) = (flow.bot.clone(), flow.reader.clone());
    app.report(Report::Onboarding(
        OnboardingStep::Bot,
        Outcome::Done,
        Detail::default(),
    ));
    let (prompt, repo) = pick.map_or((None, None), |p| (p.prompt, p.repo));
    if let Some(path) = repo.as_ref().and_then(|r| r.path.as_ref()) {
        app.call_to(Some(LOCAL), "add_project", json!({ "path": path }), |_, _, _| ());
    }
    let Some(bot) = bot else {
        return flow::end(app, DrayBotAsk { prompt: None, agent }, tx);
    };
    // Not now greets too: the bot's stock welcome asks for a name the reader already gave.
    let hello = match reader {
        Some(reader) => format!("Hi {reader}, I'm {}.", bot.name),
        None => format!("Hi, I'm {}.", bot.name),
    };
    let on = repo.map_or_else(String::new, |r| format!(" You were working on {}.", r.name));
    let args = json!({ "id": bot.id, "messages": [format!("{hello}{on} What should I start on?")] });
    app.call_to(Some(LOCAL), "greet_next", args, move |app, _, tx| {
        if flow::still(app, run).is_some() {
            flow::end(app, DrayBotAsk { prompt, agent }, tx);
        }
    });
}

/// Whether it took `key`.
pub fn key(app: &mut App, key: &Key, tx: &mut Tx) -> bool {
    match key {
        Key::Up => walk(app, -1),
        Key::Down => walk(app, 1),
        Key::Enter => start_at(app, tx),
        Key::Escape if task(app).switching => task(app).switching = false,
        Key::Escape => skip(app, tx),
        _ => return false,
    }
    true
}

fn item(i: usize, it: &Row, current: bool) -> El {
    let lead = match &it.lead {
        Lead::Number(number) => text(number.clone()).font(line(15.0, 20.0)).color(white(0.4)).nowrap(),
        Lead::Spark => icon(&SPARK, 20.0).color(white(0.6)),
        Lead::Pencil => icon(&PENCIL, 20.0).color(Color::WHITE),
    };
    let arrow = icon(&ARROW, 20.0).color(Color::WHITE).shrink_by(0.0);
    let title = text(it.title.clone())
        .font(line(20.0, 28.0))
        .color(white(if it.prompt.is_empty() { 0.6 } else { 1.0 }))
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .truncate();
    let meta = (!it.meta.is_empty()).then(|| {
        text(it.meta.clone())
            .font(line(13.0, 18.0))
            .color(white(0.4))
            .nowrap()
            .shrink_by(0.0)
    });
    button(format!("task/{i}"), &it.title, move |app, tx| start(app, i, tx))
        .w_full()
        .h(40.0)
        .shrink_by(0.0)
        .items_center()
        .gap(16.0)
        .opacity(if current { 1.0 } else { 0.55 })
        .opacity_motion(FADE)
        .animated_changes()
        .frame_motion(rune::Anim::INSTANT)
        .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
            if over {
                task(app).at = i;
            }
        })
        .child(row().w(48.0).shrink_by(0.0).child(lead))
        .child(title)
        .children(meta)
        .child(if current { arrow } else { arrow.color(white(0.0)) })
}

fn group(mark: &'static Icon, label: &'static str) -> El {
    row()
        .w_full()
        .h(28.0)
        .pl(64.0)
        .gap(8.0)
        .items_center()
        .child(icon(mark, 16.0).color(white(0.6)))
        .child(text(label).font(line(13.0, 18.0)).color(white(0.6)))
}

fn gap(tall: f32) -> El {
    el().h(tall).shrink_by(0.0)
}

fn rows(it: &Task, rows: &Rows, bot: &str) -> El {
    let own = Row {
        lead: Lead::Pencil,
        title: format!("Or tell {bot} what to do"),
        meta: String::new(),
        prompt: String::new(),
    };
    let mut lines = rows
        .all()
        .chain([&own])
        .enumerate()
        .map(|(i, r)| item(i, r, i == it.at));
    let mut drawn = Vec::new();
    if !rows.issues.is_empty() {
        drawn.push(group(&ISSUE, "Open issues"));
        drawn.extend(lines.by_ref().take(rows.issues.len()));
    }
    if !rows.prs.is_empty() {
        if !rows.issues.is_empty() {
            drawn.push(gap(32.0));
        }
        drawn.push(group(&PULL, "Your open pull requests"));
        drawn.extend(lines.by_ref().take(rows.prs.len()));
    }
    drawn.extend(lines.by_ref().take(rows.ideas.len()));
    if rows.len() > 1 {
        drawn.push(gap(12.0));
    }
    drawn.extend(lines);
    col().key("task/rows").w_full().children(drawn)
}

/// Opens the list of projects, or shuts it.
pub fn toggle(app: &mut App) {
    task(app).switching ^= true;
}

/// The face and the gap beside it.
const BESIDE_FACE: f32 = 56.0;

fn big_line(app: &App, it: &Task) -> El {
    let font = headline_type(app);
    let said = |words: &str, ink: Color| text(words.to_string()).font(font).color(ink).nowrap();
    let rest = said("What should I start on?", white(0.4))
        .truncate()
        .min_w(0.0)
        .shrink_by(1000.0);
    const LEAD: &str = "You were working on ";
    let line = row().role("heading").min_w(0.0).shrink_by(1.0);
    let Some(repo) = &it.repo else { return line.child(rest) };
    // A name with no room is left out whole, as a browser does with a button in a
    // line it cuts short.
    let whole = format!("{LEAD}{}…", repo.name);
    let (wide, _) = measure_with(&whole, &[], font, None, RichLayoutOptions::default());
    if wide > width(app) - BESIDE_FACE {
        return line.child(said(&format!("{LEAD}…"), Color::WHITE));
    }
    let under = TextDecoration::underline(0..repo.name.len())
        .color(white(if it.over { 0.7 } else { 0.3 }))
        .thickness(1.0)
        // Rune measures from where the font puts its line, CSS from the baseline.
        .offset(6.0 - font.size * 0.1);
    let name = said(&repo.name, Color::WHITE)
        .truncate()
        .min_w(0.0)
        .text_decoration(under);
    line.child(said(LEAD, Color::WHITE).shrink_by(0.0))
        .child(
            button("task/repo", &repo.name, |app, _| toggle(app))
                .min_w(0.0)
                .shrink_by(1.0)
                .on_hover_change(|app: &mut App, over, _: &mut Tx| task(app).over = over)
                .child(name),
        )
        .child(said(". ", Color::WHITE).shrink_by(0.0))
        .child(rest)
}

fn switcher(it: &Task, repos: &[Repo]) -> El {
    let rows = repos.iter().take(20).map(|repo| {
        let on = it.repo.as_ref() == Some(repo);
        let owner = repo.slug.as_ref().and_then(|s| s.split('/').next());
        let key = repo.slug.as_ref().or(repo.path.as_ref()).unwrap_or(&repo.name);
        let picked = repo.clone();
        let pick = move |app: &mut App, _: &mut Tx| {
            task(app).switching = false;
            if task(app).repo.as_ref() != Some(&picked) {
                look_in(app, Some(picked.clone()));
            }
        };
        let cut = |e: El| e.min_w(0.0).truncate();
        button(format!("repo/{key}"), &repo.name, pick)
            .w_full()
            .h(36.0)
            .px(12.0)
            .gap(12.0)
            .radius(8.0)
            .shrink_by(0.0)
            .items_center()
            .justify_between()
            .hover_fill(white(0.1))
            .child(cut(text(repo.name.clone())
                .font(line(15.0, type_::line(22.5)))
                .color(white(if on { 1.0 } else { 0.7 }))))
            .children(owner.map(|owner| cut(text(owner.to_string()).font(line(12.0, 18.0)).color(white(0.3)))))
    });
    col()
        .key("task/switcher")
        .absolute(56.0, 48.0)
        .w(320.0)
        .max_h(360.0)
        .padding(4.0)
        .radius(12.0)
        .fill(Color::srgb(0x1c1c1c))
        .shadow(8.0, 32.0, Color::BLACK.alpha(170.0 / 255.0))
        .scroll(ScrollSpec::default())
        .children(rows)
}

/// The step, `t` seconds in.
pub fn page(app: &App, t: f32) -> Option<El> {
    let shown = flow::shown(app)?;
    let it = &shown.task;
    let since = it.since.map_or(0.0, |since| (shown.clock - since) as f32);
    let since = if app.window.get().reduced_motion { RISE } else { since };
    let head = row()
        .w(width(app))
        .h(40.0)
        .items_center()
        .gap(16.0)
        // The switcher hangs out of it, over the rows.
        .paint_order(1)
        .child(face(app, &shown.avatar, 40.0, "small", false))
        .child(big_line(app, it))
        .children(
            it.repos
                .as_deref()
                .filter(|_| it.switching)
                .map(|repos| switcher(it, repos)),
        );
    let below = match &it.rows {
        None => {
            let at = it.repo.as_ref().map_or_else(String::new, |r| format!(" at {}", r.name));
            text(format!("Looking{at}…"))
                .key("task/looking")
                .font(line(15.0, 20.0))
                .color(white(0.3))
                .pl(64.0)
        }
        Some(found) => rows(it, found, shown.bot_name()),
    };
    let body = body()
        .child(head)
        .child(col().w(width(app)).mt(48.0).child(rise(below, since)));
    let keys = hints([
        hint(&["↑", "↓"], "Pick"),
        hint(&["↵"], "Start").does(start_at),
        hint(&["esc"], "Not now").bright().does(skip),
    ]);
    Some(step(rise(body, t), keys, None))
}

macro_rules! glyph {
    ($id:literal, $body:literal) => {
        Icon::svg($id, concat!(r#"<svg viewBox="0 0 24 24">"#, $body, "</svg>"))
    };
}

static SPARK: Icon = glyph!(
    "first-run-spark",
    r#"<path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z" fill="currentColor"/>"#
);
static PENCIL: Icon = glyph!(
    "first-run-pencil",
    r#"<path d="M15.6 4.4a2 2 0 0 1 2.8 0l1.2 1.2a2 2 0 0 1 0 2.8L18 10l-4-4zM12.6 7.4l4 4L8 20H4v-4z" fill="currentColor"/>"#
);
static ISSUE: Icon = glyph!(
    "first-run-issue",
    r#"<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="1.8"/><circle cx="12" cy="12" r="1.8" fill="currentColor"/>"#
);
static PULL: Icon = glyph!(
    "first-run-pull",
    r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="2.2"/><circle cx="6" cy="18" r="2.2"/><circle cx="18" cy="18" r="2.2"/><path d="M6 8.2v7.6M18 15.8V9a3 3 0 0 0-3-3h-4M13 4l-2 2 2 2"/></g>"#
);
static ARROW: Icon = glyph!(
    "first-run-arrow",
    r#"<path d="M5 12h14M13 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#
);

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(slug: Option<&str>, path: Option<&str>) -> Repo {
        Repo {
            name: "pennant".into(),
            slug: slug.map(str::to_string),
            path: path.map(str::to_string),
        }
    }

    #[test]
    fn projects_come_last_picked_first_then_the_github_repos_they_lack() {
        let project = |name: &str, remote: Value, at: &str| json!({ "path": format!("/c/{name}"), "name": name, "remote": remote, "lastSelected": at });
        let attached = projects(Ok(json!([
            project("old", json!("gitlab.com/maya/old"), "2026-01-01T00:00:00Z"),
            project("pennant", json!("github.com/Maya/Pennant"), "2026-02-01T00:00:00Z"),
        ])));
        let github = list(Ok(
            json!([{ "slug": "maya/pennant", "path": "/c/pennant" }, { "slug": "maya/site" }]),
        ));
        let all = with_github(attached, github);
        let named: Vec<_> = all.iter().map(|r| (r.name.as_str(), r.slug.as_deref())).collect();
        assert_eq!(
            named,
            [
                ("pennant", Some("Maya/Pennant")),
                ("old", None),
                ("site", Some("maya/site"))
            ]
        );
    }

    #[test]
    fn an_issue_and_a_pull_request_are_told_whole() {
        let here = repo(Some("maya-k/pennant"), Some("/c/pennant"));
        let issues = list(Ok(json!([{ "identifier": "maya-k/pennant#241", "title": "Cut off" }])));
        let rows = issue_rows(&here, "maya-k/pennant", issues);
        assert_eq!(rows[0].lead, Lead::Number("#241".into()));
        assert_eq!(
            rows[0].prompt,
            "Start on maya-k/pennant#241 (checked out at /c/pennant): Cut off"
        );
        let pull = |number: u32, repo: &str, state: &str, listing: Value| json!({ "repo": repo, "mark": { "number": number, "state": state, "headRefName": "csv", "listing": listing } });
        let search = json!({ "prs": [
            pull(1, "maya-k/site", "OPEN", json!(null)),
            pull(2, "Maya-K/Pennant", "MERGED", json!(null)),
            pull(3, "Maya-K/Pennant", "OPEN", json!(null)),
            pull(4, "maya-k/pennant", "OPEN", json!({ "title": "Retry" })),
            pull(5, "maya-k/pennant", "OPEN", json!(null)),
        ] });
        let rows = pull_rows(&repo(None, None), "maya-k/pennant", &search);
        let told: Vec<_> = rows.iter().map(|r| r.prompt.as_str()).collect();
        assert_eq!(
            told,
            ["Pick up maya-k/pennant#3: csv", "Pick up maya-k/pennant#4: Retry"]
        );
    }

    #[test]
    fn an_idea_says_where_it_is_and_how_old() {
        let now = 1_000 * 86_400_000;
        let idea = |at: Value| json!({ "title": "t", "detail": "main", "at": at, "prompt": "Test it." });
        let secs = |back: i64| json!(now / 1000 - back);
        let found = json!([
            idea(json!(null)),
            idea(secs(5)),
            idea(secs(3 * 3600)),
            idea(secs(86_400)),
            idea(secs(2 * 86_400))
        ]);
        let rows = idea_rows(&repo(None, None), "/c/pennant", list(Ok(found)), now);
        let metas: Vec<_> = rows.iter().map(|r| r.meta.as_str()).collect();
        assert_eq!(
            metas,
            ["main", "main · 1m", "main · 3h", "main · yesterday", "main · 2d"]
        );
        assert_eq!(rows[0].prompt, "Test it. It's in pennant, at /c/pennant.");
    }
}

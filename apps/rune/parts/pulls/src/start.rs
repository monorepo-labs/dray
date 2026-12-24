//! Starting a task on the picked pull request: what it runs on, the box it is
//! written in (`StartBox` in `PullDetail.tsx`), and the start itself.

use rune::{Cursor, El, KeyEvent, ScrollSpec, TextEdit, Tx, col, icon, row, text, text_input};
use ui_base::agents::effort_label;
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::models::Model;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Item, Menu, grow, pill_segmented, shadows};
use ui_base::new_task::{last_task_picks, usable_pick};
use ui_base::store::time::now_millis;
use ui_base::store::{LOCAL, server_of_path, unreached};
use ui_base::theme::ScrollBar;
use ui_base::{App, ModelPick, Place, Value, error_text, faces, fade, json, new_id, radius, type_};

use crate::inbox::{Checkout, InboxRow, pr_prompt};
use crate::prs::{PullRequest, pr_repo_slug, slug_of};
use crate::reads::{self, picked_pull};
use crate::{Pane, State, data, gutter, overflowed, state};

/// How long a session with no prompt in its log may still be starting.
const STARTING_MS: i64 = 60_000;
/// The switch's last side, and the bot a task last went to.
const MODE: &str = "dray.prStartMode";
const BOT: &str = "dray.prStartBot";
const BOT_MENU: &str = "pulls/start-bot";

/// The last start, until its server answers it, so trying again can't make two.
#[derive(Clone)]
pub struct Sent {
    words: String,
    session: String,
    server: String,
    at: i64,
    /// Still unanswered.
    pub out: bool,
    /// The link dropped after it went, so its answer may have been lost.
    pub unsure: bool,
}

/// The repo being cloned for a start, and where.
pub struct Cloning {
    pub slug: String,
    pub on: String,
    /// git's last word on it, empty before its first.
    pub said: String,
}

/// Takes what a plain task would run on from the latest task, since that agent
/// did the work, else from the composer. Once per task, so changing that task's
/// own model later moves nothing here, and never over the reader's own pick.
pub fn seed(app: &mut App) {
    let Some(row) = data::listing(app).picked else { return };
    let latest = data::sessions_for(app, &row).first().map(|i| {
        let pick = ModelPick {
            harness: i.harness,
            model: i.model.clone(),
            effort: i.effort,
            fast: i.fast,
        };
        (i.session_id.clone(), pick)
    });
    let first = || last_task_picks(app).on;
    let pane = &state(app).pane;
    let next = match latest {
        Some((id, pick)) if !pane.touched && pane.seeded.as_ref() != Some(&id) => (Some(id), pick),
        _ if pane.picks.is_none() => (None, first()),
        _ => return,
    };
    let pane = &mut app.part_mut::<State>().pane;
    let other_agent = pane.picks.as_ref().is_some_and(|p| p.harness != next.1.harness);
    pane.seeded = next.0;
    pane.picks = Some(next.1);
    if other_agent {
        models(app);
    }
}

/// What a plain task would run on, put right once the agent's list is in, or a
/// model it no longer runs would reach the server.
pub fn picks(app: &App) -> ModelPick {
    let pick = state(app).pane.picks.clone().unwrap_or_else(|| last_task_picks(app).on);
    match state(app).models.get(&(server(app), pick.harness.wire_name())) {
        Some(models) => usable_pick(pick, models),
        None => pick,
    }
}

/// Where a plain task on the open pull request would run.
fn server(app: &App) -> String {
    let row = data::listing(app).picked;
    row.map_or(LOCAL.into(), |row| server_of_path(&place(app, &row)).into())
}

/// The checkout it would run in, or the stand-in for one still to be cloned.
fn place(app: &App, row: &InboxRow) -> String {
    data::machines(app, row).pick(state(app).pane.machine.as_deref()).into()
}

/// Reads the list the picker and the repair above need: again each time, since
/// an updated agent runs models the held list lacks. That one is used meanwhile.
pub fn models(app: &mut App) {
    let Some(row) = data::listing(app).picked.filter(|row| bot(app, row).is_none()) else {
        return;
    };
    let server = server_of_path(&place(app, &row)).to_string();
    let harness = picks(app).harness.wire_name();
    let of = (server.clone(), harness.clone());
    if !app.part_mut::<State>().asked_models.insert(of.clone()) {
        return;
    }
    let args = json!({ "harness": harness });
    app.call_to(Some(&server), "list_models", args, move |app, reply, _| {
        let state = app.part_mut::<State>();
        state.asked_models.remove(&of);
        if let Some(list) = reply.ok().and_then(|v| serde_json::from_value::<Vec<Model>>(v).ok())
            && !list.is_empty()
        {
            state.models.insert(of, list);
        }
    });
}

/// The task would run somewhere else now, whose models may be others.
pub fn models_moved(app: &mut App) {
    if state(app).open
        && !state(app)
            .models
            .contains_key(&(server(app), picks(app).harness.wire_name()))
    {
        models(app);
    }
}

/// The bots a pull request can go to: those on the server its task runs on, the
/// only ones whose task can be made in that checkout.
fn bots<'a>(app: &'a App, row: &InboxRow) -> Vec<&'a Bot> {
    let plan = data::checkout(app, row);
    let there = |b: &&Bot| server_of_path(&b.path) == data::plan_server(&plan);
    app.store.bots.iter().filter(there).collect()
}

fn chosen<'a>(app: &App, bots: &[&'a Bot]) -> Option<&'a Bot> {
    let last = app.prefs.str(BOT);
    let last = bots.iter().find(|b| Some(b.id.as_str()) == last);
    last.or(bots.first()).copied()
}

/// The bot the task goes to, or `None` for the reader's own.
fn bot<'a>(app: &'a App, row: &InboxRow) -> Option<&'a Bot> {
    chosen(app, &bots(app, row)).filter(|_| app.prefs.str(MODE) != Some("task"))
}

pub fn draft_mut<'a>(app: &'a mut App, url: &str) -> &'a mut TextEdit {
    let drafts = &mut app.part_mut::<State>().drafts;
    drafts.entry(url.into()).or_insert_with(|| TextEdit::new(""))
}

/// Only a pull request that is read, and whose branch can be pushed to, can be started on.
pub fn can_start(app: &App, row: &InboxRow) -> bool {
    picked_pull(app, row).is_some() && !row.listing.is_cross_repository && !state(app).pane.starting
}

/// Starts the task: makes the checkout it runs in first where there is none.
pub fn start(app: &mut App) {
    let Some(row) = data::listing(app).picked else { return };
    if !can_start(app, &row) {
        return;
    }
    let Some(pr) = picked_pull(app, &row) else { return };
    let prompt = prompt(app, &row, pr);
    let picks = picks(app);
    let bot = bot(app, &row).map(|b| b.id.clone());
    if let Some(id) = &bot {
        app.prefs.set(BOT, id.as_str());
    }
    let pane = &mut app.part_mut::<State>().pane;
    pane.starting = true;
    pane.error = None;
    let ask = Ask {
        prompt,
        picks,
        bot,
        pane: state(app).pane.id,
        row,
    };
    // A plain task runs on the machine picked: its checkout, or a clone there.
    if ask.bot.is_none() {
        let machines = data::machines(app, &ask.row);
        let place = place(app, &ask.row);
        let slug = slug_of(&ask.row.key).map(str::to_string);
        let slug = slug.or_else(|| pr_repo_slug(&ask.row.mark.url));
        match slug.filter(|_| machines.clones.contains(&place)) {
            Some(slug) => return clone(app, slug, server_of_path(&place).into(), ask),
            None if machines.places.iter().any(|p| p.path == place) => return launch(app, place, ask),
            None => {}
        }
    }
    match data::checkout(app, &ask.row) {
        Checkout::Here(path) => launch(app, path, ask),
        Checkout::Attach(path) => attach(app, path, ask),
        Checkout::Clone(slug) => clone(app, slug, LOCAL.into(), ask),
    }
}

fn prompt(app: &App, row: &InboxRow, pr: &PullRequest) -> String {
    let draft = state(app).drafts.get(&row.mark.url);
    let words = draft.map(|d| d.text.as_str()).unwrap_or_default();
    pr_prompt(pr, &state(app).pane.ticked, words)
}

struct Ask {
    prompt: String,
    picks: ModelPick,
    bot: Option<String>,
    row: InboxRow,
    /// The pane it was asked from.
    pane: u64,
}

/// The pane it was asked from, while that is still open.
fn pane<'a>(app: &'a mut App, ask: &Ask) -> Option<&'a mut Pane> {
    let pane = &mut app.part_mut::<State>().pane;
    (pane.id == ask.pane).then_some(pane)
}

fn failed(app: &mut App, ask: &Ask, why: String) {
    if let Some(pane) = pane(app, ask) {
        pane.starting = false;
        pane.cloning = None;
        pane.error = Some(why);
    }
}

fn attach(app: &mut App, path: String, ask: Ask) {
    let on = server_of_path(&path).to_string();
    app.call(
        "add_project",
        json!({ "path": path }),
        move |app, reply, _| match reply {
            Err(e) => failed(app, &ask, format!("Could not attach {path}: {}", error_text(&e))),
            Ok(list) => {
                app.land_projects(&on, list);
                reads::sync(app);
                made(app, |p| p == path, ask);
            }
        },
    );
}

fn clone(app: &mut App, slug: String, on: String, ask: Ask) {
    if let Some(pane) = pane(app, &ask) {
        pane.cloning = Some(Cloning {
            slug: slug.clone(),
            on: on.clone(),
            said: String::new(),
        });
    }
    let before: Vec<_> = app.store.projects.iter().map(|p| p.path.clone()).collect();
    app.call_to(
        Some(&on.clone()),
        "clone_github_repo",
        json!({ "slug": slug }),
        move |app, reply, _| match reply {
            Err(e) => {
                let why = format!("Could not clone {slug} into ~/dray: {}", error_text(&e));
                failed(app, &ask, why);
            }
            Ok(list) => {
                app.land_projects(&on, list);
                reads::sync(app);
                if let Some(pane) = pane(app, &ask) {
                    pane.cloning = None;
                }
                // The one entry not listed before, else any whose remote is the repo:
                // two checkouts can share a folder's name.
                let of_repo = |new: bool| {
                    let projects = app.store.projects.iter().filter(|p| server_of_path(&p.path) == on);
                    let mut found =
                        projects.filter(|p| p.remote.as_ref().map(|r| r.to_lowercase()) == Some(ask.row.repo.clone()));
                    found
                        .find(|p| !new || !before.contains(&p.path))
                        .map(|p| p.path.clone())
                };
                let path = of_repo(true).or_else(|| of_repo(false));
                made(app, |p| Some(p) == path.as_deref(), ask);
            }
        },
    );
}

fn made(app: &mut App, is: impl Fn(&str) -> bool, ask: Ask) {
    let path = app.store.projects.iter().find(|p| is(&p.path)).map(|p| p.path.clone());
    match path {
        Some(path) => launch(app, path, ask),
        None => failed(
            app,
            &ask,
            "The checkout was made but is not in the project list.".into(),
        ),
    }
}

fn launch(app: &mut App, path: String, ask: Ask) {
    let bot = ask.bot.clone().unwrap_or_default();
    let harness = ask.picks.harness.wire_name();
    let words = format!("{path}|{}|{harness}|{bot}|{}", ask.row.mark.number, ask.prompt);
    let unsure = |s: &Sent| match s.server == LOCAL {
        true => s.out || s.unsure || !app.connected(),
        false => app.machines.servers.connected(&s.server),
    };
    let last = state(app).sent.clone().filter(|s| s.words == words && unsure(s));
    let Some(last) = last else {
        return send(app, path, ask, words, new_id());
    };
    // Only that session's own log says whether the lost start landed.
    let args = json!({ "sessionId": last.session, "turns": 8 });
    let server = last.server.clone();
    app.call_to(
        Some(&server),
        "get_session_by_id",
        args,
        move |app, reply, _| match reply {
            Err(e) => failed(app, &ask, error_text(&e)),
            // The server answers a second start of one id with the first's session.
            Ok(Value::Null) => send(app, path, ask, words, last.session),
            Ok(found) => {
                let prompted = |e: &Value| e["payload"]["type"] == "user_message";
                if found["events"].as_array().is_some_and(|all| all.iter().any(prompted)) {
                    forget(app, &last.session);
                    started(app, &ask);
                } else if found["status"] == "in_progress" || now_millis() - last.at < STARTING_MS {
                    let why = "The task is still starting. Try again in a moment.";
                    failed(app, &ask, why.into());
                } else {
                    send(app, path, ask, words, new_id());
                }
            }
        },
    );
}

fn send(app: &mut App, path: String, ask: Ask, words: String, session: String) {
    let server = server_of_path(&path).to_string();
    let args = json!({
        "sessionId": session,
        "prompt": ask.prompt,
        "harness": ask.picks.harness.wire_name(),
        "model": ask.picks.model,
        "effort": ask.picks.effort,
        // Always Auto: the pane offers no stance, so none is carried over unseen.
        "permissionMode": "auto",
        "fast": ask.picks.fast,
        "cwd": path,
        "prHead": { "branch": ask.row.mark.head_ref_name, "repo": ask.row.repo },
        "prNumber": ask.row.mark.number,
        "bot": ask.bot,
    });
    app.part_mut::<State>().sent = Some(Sent {
        words,
        session: session.clone(),
        server: server.clone(),
        at: now_millis(),
        out: true,
        unsure: false,
    });
    app.call("start_pr_session", args, move |app, reply, _| match reply {
        Ok(item) => {
            forget(app, &session);
            if let Ok(item) = serde_json::from_value::<SessionIndexItem>(item) {
                reads::add_session(app, item);
            }
            started(app, &ask);
        }
        Err(e) => {
            let said = error_text(&e);
            refused(app, session, &said);
            failed(
                app,
                &ask,
                if said.contains("unknown command") {
                    app.cloud.too_old(&server).text
                } else {
                    said
                },
            );
        }
    });
}

/// A refusal is an answer, so trying again is a new start. This machine's
/// dropped link fails a call the same way, and says it is down only after, hence
/// the wait; another's says so itself.
fn refused(app: &mut App, session: String, error: &str) {
    let sent = &mut app.part_mut::<State>().sent;
    let Some(own) = sent.as_mut().filter(|s| s.session == session) else {
        return;
    };
    if own.server != LOCAL {
        if !unreached(error) {
            *sent = None;
        }
        return;
    }
    own.out = false;
    let links = state(app).links;
    reads::later(app, 500, move |app, _| {
        if app.connected() && state(app).links == links {
            forget(app, &session);
        }
    });
}

fn forget(app: &mut App, session: &str) {
    app.part_mut::<State>().sent.take_if(|s| s.session == session);
}

/// The words and the ticks go only now, so a start that failed keeps both.
fn started(app: &mut App, ask: &Ask) {
    // Emptied, not dropped, or the caret goes with it.
    if let Some(draft) = app.part_mut::<State>().drafts.get_mut(&ask.row.mark.url) {
        let focused = draft.focused;
        *draft = TextEdit::new("");
        draft.focused = focused;
    }
    if let Some(pane) = pane(app, ask) {
        pane.starting = false;
        pane.cloning = None;
        pane.ticked.clear();
    }
}

/// git's own line while a clone runs. "Cloning into" names a folder the reader never sees.
pub fn clone_progress(app: &mut App, payload: &Value) {
    let line = payload["line"].as_str().unwrap_or_default();
    let from = app.machines.from().to_string();
    if let Some(Cloning { slug, on, said }) = &mut app.part_mut::<State>().pane.cloning
        && payload["slug"] == slug.as_str()
        && *on == from
        && !line.starts_with("Cloning into")
    {
        *said = line.into();
    }
}

/// The box: the reader's words, and under them who the task goes to, what it
/// runs on, and the arrow that starts it.
pub fn start_box(app: &App, row_: &InboxRow) -> El {
    let look = app.look();
    let c = &look.c;
    let to = bot(app, row_);
    let bots = bots(app, row_);
    let several = bots.len() > 1;

    let switch = chosen(app, &bots).map(|bot| {
        let name = if several { "Bot" } else { bot.name.as_str() };
        let label = |words: &str, on: bool| {
            let words = text(words).font(type_::UI);
            if on {
                words.color(c.foreground)
            } else {
                words.color(c.muted_foreground).group_color(c.foreground)
            }
        };
        let own = row()
            .gap(4.0)
            .items_center()
            .children((!several).then(|| faces::bot_face(look, &faces::Avatar::of(bot), 14.0, faces::Mood::Idle)))
            .child(label(name, to.is_some()));
        let halves = vec![
            (name.to_string(), own),
            ("Task".to_string(), label("Task", to.is_none())),
        ];
        let at = to.is_none() as usize;
        pill_segmented(look, "pulls/start-as", "Start as", halves, at, |i, half| {
            half.on_press(move |app: &mut App| {
                app.prefs.set(MODE, ["bot", "task"][i]);
                models(app);
            })
        })
    });
    let mut tools = row().grow(1.0).min_w(0.0).gap(2.0).items_center().clip_x();
    tools = match to {
        Some(bot) if several => tools.child(bot_menu(app, &bots, bot)),
        Some(_) => tools,
        None => {
            let machines = data::machines(app, row_);
            let place = machines.pick(state(app).pane.machine.as_deref());
            tools
                .child(model(app, &picks(app), server_of_path(place)))
                .children(app.draw(Place::StartMachine(&machines.places, place)))
        }
    };
    let pane = &state(app).pane;
    let title = match to {
        _ if pane.cloning.is_some() => "Cloning…".to_string(),
        _ if pane.starting => "Starting…".to_string(),
        Some(bot) => format!("Start task in {}", bot.name),
        None => "Start task".to_string(),
    };
    let arrow = send_button(app, !can_start(app, row_), &title);
    let foot = row()
        .min_w(0.0)
        .gap(4.0)
        .h(if !bots.is_empty() { 42.2 } else { 41.0 })
        .px(12.0)
        .pb(12.0)
        .items_center()
        .children(switch)
        .child(tools)
        .child(arrow);

    let mut lift = look.shadow("--shadow-composer");
    if lift.is_empty() {
        lift = look.shadow("--shadow-surface");
    }
    shadows(col(), lift)
        .key("pulls/start")
        .w_full()
        .radius(radius::SHEET)
        .border(1.0, c.edge_surface)
        .padding(1.0)
        .fill(c.composer)
        .child(words(app, &row_.mark.url))
        .child(foot)
}

/// Grows with what is typed, from 56 to 192, then scrolls.
fn words(app: &App, url: &str) -> El {
    let c = &app.look().c;
    let blank = TextEdit::new("");
    let edit = state(app).drafts.get(url).unwrap_or(&blank);
    let url = url.to_string();
    let hint = "What should the agent do with this pull request?";
    let field = text_input(edit, type_::UI)
        .key("pulls/start-text")
        .w_full()
        .min_h(56.0)
        .pl(12.0)
        .pr(12.0 + gutter(state(app).words_overflow))
        .pt(12.0)
        .pb(4.0)
        .color(c.foreground)
        .placeholder(hint, c.muted_foreground)
        .label(hint)
        .no_focus_ring()
        .return_inserts_newline(true)
        .on_edit(move |app: &mut App| draft_mut(app, &url))
        .on_input_key(|app: &mut App, key: &KeyEvent, _| {
            let go = key.key == rune::Key::Enter && (key.mods.cmd || key.mods.ctrl);
            if go {
                start(app);
            }
            go
        });
    col()
        .key("pulls/start-scroll")
        .w_full()
        .min_h(56.0)
        .max_h(192.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(|app: &mut App, at, tx| overflowed(&mut app.part_mut::<State>().words_overflow, at, tx))
        .child(field)
        .scroll_bar_styled(app.look().scroll_bar())
}

/// The switch's bot, beside it where there are several.
fn bot_menu(app: &App, bots: &[&Bot], bot: &Bot) -> El {
    let look = app.look();
    let c = &look.c;
    let open = app.menu(BOT_MENU).cloned();
    if let Some(open) = &open {
        let entries = bots.iter().map(|b| {
            let id = b.id.clone();
            Entry::from(
                Item::new(b.name.clone())
                    .truncate()
                    .lead(faces::bot_face(look, &faces::Avatar::of(b), 16.0, faces::Mood::Idle))
                    .checked(b.id == bot.id)
                    .on_select(move |app: &mut App, _| app.prefs.set(BOT, id.as_str())),
            )
        });
        let menu = Menu::new(BOT_MENU, open.at.clone(), entries.collect()).width(224.0);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let key = "pulls/start-bot-trigger";
    row()
        .key(key)
        .role("button")
        .label(bot.name.clone())
        .expanded(open.is_some())
        .min_w(0.0)
        .gap(4.0)
        .px(4.0)
        .py(2.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .hover_fill(look.var("--sidebar-accent"))
        .child(faces::bot_face(look, &faces::Avatar::of(bot), 14.0, faces::Mood::Idle))
        .child(text(bot.name.clone()).font(type_::UI).color(c.foreground).truncate())
        .child(icon(&lucide::CHEVRON_DOWN, 12.0).color(fade(c.foreground, 0.6)))
        .on_press(move |app: &mut App| app.open_menu(BOT_MENU, At::Key(key.into(), rune::Side::Bottom)))
}

/// The composer's model picker on this pick, or, while no part draws one, its words alone.
fn model(app: &App, pick: &ModelPick, server: &str) -> El {
    if let Some(picker) = app.draw(Place::StartModel(pick, server)) {
        return picker;
    }
    let id: String =
        serde_json::to_value(&pick.model).map_or_else(|_| String::new(), |v| v.as_str().unwrap_or_default().into());
    let models = state(app).models.get(&(server.into(), pick.harness.wire_name()));
    let known = models.and_then(|all| all.iter().find(|m| m.id == pick.model));
    let label = match known {
        Some(model) => model.label.clone(),
        None if id.is_empty() => "Select Model".into(),
        None => id.rsplit('/').next().unwrap_or(&id).into(),
    };
    let effort = pick.effort.map(effort_label);
    let ink = app.look().c.muted_foreground;
    let part = |words: String, ink| text(words).font(type_::medium(type_::UI)).color(ink).truncate();
    row()
        .min_w(0.0)
        .gap(4.0)
        .px(6.0)
        .child(part(label, ink))
        .children(effort.map(|e| part(e.into(), fade(ink, 0.6))))
        .child(grow())
}

/// `SendButton.tsx` at rest: the one filled button in the brand's own colour.
fn send_button(app: &App, off: bool, title: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let button = row()
        .key("pulls/start-send")
        .role("button")
        .label(title)
        .size(28.0, 28.0)
        .center()
        .radius(14.0);
    // The words are on a box around it, since one switched off shows no tooltip.
    let around = |button: El| row().child(button).help(title).help_side(rune::Side::Top);
    let glyph = icon(&lucide::ARROW_UP, 16.0);
    if off {
        return around(
            button
                .disabled(true)
                .fill(c.muted)
                .child(glyph.color(c.muted_foreground)),
        );
    }
    let button = shadows(button, look.shadow("--shadow-button"))
        .cursor(Cursor::Pointer)
        .fill(c.primary)
        .hover_fill(fade(c.primary, 0.9))
        .press_offset(0.0, 1.0)
        .child(glyph.color(c.primary_foreground))
        .on_press(|app: &mut App, _: &mut Tx| start(app));
    around(button)
}

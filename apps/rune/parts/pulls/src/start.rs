//! Starting a task on the picked pull request: what it runs on, the box it is
//! written in (`StartBox` in `PullDetail.tsx`), and the start itself.

use rune::{Cursor, El, KeyEvent, ScrollSpec, TextEdit, Tx, col, icon, row, text, text_input};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::{Effort, Model, ModelId};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::lucide;
use ui_base::kit::{At, Entry, Item, Menu, grow, pill_segmented, shadows};
use ui_base::store::time::now_millis;
use ui_base::{App, ModelPick, Place, Value, error_text, faces, fade, json, new_id, radius, type_};

use crate::inbox::{Checkout, InboxRow, pr_prompt};
use crate::prs::PullRequest;
use crate::reads::{self, picked_pull};
use crate::{Pane, State, data, state};

/// How long a session with no prompt in its log may still be starting.
const STARTING_MS: i64 = 60_000;
/// The switch's last side, and the bot a task last went to.
const MODE: &str = "dray.prStartMode";
const BOT: &str = "dray.prStartBot";
const BOT_MENU: &str = "pulls/start-bot";

/// A start that may have gone out unanswered, so trying again can't make two.
pub struct Sent {
    words: String,
    session: String,
    at: i64,
    /// The link dropped after it went, so its answer may have been lost.
    pub unsure: bool,
}

/// What a harness runs with nothing picked. Empty lets the agent choose.
fn default_model(harness: Harness) -> &'static str {
    match harness {
        Harness::ClaudeCode => "opus",
        Harness::Codex => "gpt-6.2-sol",
        Harness::Grok => "grok-4.7",
        Harness::Antigravity => "gemini-4-hydrogen",
        _ => "",
    }
}

fn model_id(id: &str) -> ModelId {
    serde_json::from_value(json!(id)).expect("a model id is any string")
}

/// The composer's own last picks, for a pull request with no task yet.
fn remembered(app: &App) -> ModelPick {
    let prefs = app.prefs.get("ade.composerPrefs").cloned().unwrap_or_default();
    let harness = serde_json::from_value(prefs["harness"].clone()).unwrap_or(Harness::ClaudeCode);
    let model = prefs["modelByHarness"][harness.wire_name()].as_str();
    let model = model.unwrap_or(default_model(harness));
    ModelPick {
        harness,
        model: model_id(model),
        effort: serde_json::from_value(prefs["effortByModel"][model].clone()).unwrap_or(None),
        fast: prefs["fast"].as_bool().unwrap_or(false),
    }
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
    let first = || remembered(app);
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
    let pick = state(app).pane.picks.clone().unwrap_or_else(|| remembered(app));
    match state(app).models.get(&pick.harness.wire_name()) {
        Some(models) => repaired(models, pick),
        None => pick,
    }
}

fn repaired(models: &[Model], pick: ModelPick) -> ModelPick {
    let by = |id: &ModelId| models.iter().find(|m| m.id == *id);
    let fallback = default_model(pick.harness);
    let runs = by(&pick.model).or_else(|| {
        let own = by(&model_id(fallback));
        own.or_else(|| models.first().filter(|_| !fallback.is_empty()))
    });
    let Some(model) = runs else { return pick };
    let offered = |e: &Effort| model.efforts.contains(e);
    let wanted = [pick.effort, model.default_effort, Some(Effort::High)];
    let effort = wanted.into_iter().flatten().find(offered);
    ModelPick {
        model: model.id.clone(),
        effort: effort.or(model.efforts.last().copied()),
        ..pick
    }
}

/// Reads the list the picker and the repair above need: again each time, since
/// an updated agent runs models the held list lacks. That one is used meanwhile.
pub fn models(app: &mut App) {
    if bot(app).is_some() || data::listing(app).picked.is_none() {
        return;
    }
    let harness = picks(app).harness.wire_name();
    if !app.part_mut::<State>().asked_models.insert(harness.clone()) {
        return;
    }
    app.call("list_models", json!({ "harness": harness }), move |app, reply, _| {
        let state = app.part_mut::<State>();
        state.asked_models.remove(&harness);
        if let Some(list) = reply.ok().and_then(|v| serde_json::from_value::<Vec<Model>>(v).ok())
            && !list.is_empty()
        {
            state.models.insert(harness, list);
        }
    });
}

/// The bots a pull request can go to: this machine's, the only one held yet.
fn chosen(app: &App) -> Option<&Bot> {
    let last = app.prefs.str(BOT);
    let bots = &app.store.bots;
    bots.iter().find(|b| Some(b.id.as_str()) == last).or(bots.first())
}

/// The bot the task goes to, or `None` for the reader's own.
fn bot(app: &App) -> Option<&Bot> {
    chosen(app).filter(|_| app.prefs.str(MODE) != Some("task"))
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
    let bot = bot(app).map(|b| b.id.clone());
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
    match data::checkout(app, &ask.row) {
        Checkout::Here(path) => launch(app, path, ask),
        Checkout::Attach(path) => attach(app, path, ask),
        Checkout::Clone(slug) => clone(app, slug, ask),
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
    app.call(
        "add_project",
        json!({ "path": path }),
        move |app, reply, tx| match reply {
            Err(e) => failed(app, &ask, format!("Could not attach {path}: {}", error_text(&e))),
            Ok(list) => {
                let picked = app.store.land_projects(list);
                app.run(picked, tx);
                reads::sync(app);
                made(app, |p| p == path, ask);
            }
        },
    );
}

fn clone(app: &mut App, slug: String, ask: Ask) {
    if let Some(pane) = pane(app, &ask) {
        pane.cloning = Some((slug.clone(), String::new()));
    }
    let before: Vec<_> = app.store.projects.iter().map(|p| p.path.clone()).collect();
    app.call(
        "clone_github_repo",
        json!({ "slug": slug }),
        move |app, reply, tx| match reply {
            Err(e) => {
                let why = format!("Could not clone {slug} into ~/dray: {}", error_text(&e));
                failed(app, &ask, why);
            }
            Ok(list) => {
                let picked = app.store.land_projects(list);
                app.run(picked, tx);
                reads::sync(app);
                if let Some(pane) = pane(app, &ask) {
                    pane.cloning = None;
                }
                // The one entry not listed before, else any whose remote is the repo:
                // two checkouts can share a folder's name.
                let of_repo = |new: bool| {
                    let projects = app.store.projects.iter();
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
    let link_up = app.connected();
    let last = app.part_mut::<State>().sent.take();
    let last = last.filter(|s| s.words == words && (s.unsure || !link_up));
    let Some(last) = last else {
        return send(app, path, ask, words, new_id());
    };
    // Only that session's own log says whether the lost start landed.
    let args = json!({ "sessionId": last.session, "turns": 8 });
    app.call("get_session_by_id", args, move |app, reply, _| match reply {
        Err(e) => {
            app.part_mut::<State>().sent = Some(last);
            failed(app, &ask, error_text(&e));
        }
        // The server answers a second start of one id with the first's session.
        Ok(Value::Null) => send(app, path, ask, words, last.session),
        Ok(found) => {
            let prompted = |e: &Value| e["payload"]["type"] == "user_message";
            if found["events"].as_array().is_some_and(|all| all.iter().any(prompted)) {
                started(app, &ask);
            } else if found["status"] == "in_progress" || now_millis() - last.at < STARTING_MS {
                app.part_mut::<State>().sent = Some(last);
                let why = "The task is still starting. Try again in a moment.";
                failed(app, &ask, why.into());
            } else {
                send(app, path, ask, words, new_id());
            }
        }
    });
}

fn send(app: &mut App, path: String, ask: Ask, words: String, session: String) {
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
        at: now_millis(),
        unsure: false,
    });
    app.call("start_pr_session", args, move |app, reply, _| match reply {
        Ok(item) => {
            app.part_mut::<State>().sent = None;
            if let Ok(item) = serde_json::from_value::<SessionIndexItem>(item) {
                reads::add_session(app, item);
            }
            started(app, &ask);
        }
        Err(e) => {
            forget_refused(app, session);
            let said = error_text(&e);
            let machine = if cfg!(target_os = "macos") { "Mac" } else { "machine" };
            failed(
                app,
                &ask,
                if said.contains("unknown command") {
                    format!("This {machine} needs an update")
                } else {
                    said
                },
            );
        }
    });
}

/// A refusal is an answer, so trying again is a new start. A dropped link fails
/// a call the same way, and says it is down only after, hence the wait.
fn forget_refused(app: &mut App, session: String) {
    let links = state(app).links;
    reads::later(app, 500, move |app, _| {
        let up = app.connected();
        let state = app.part_mut::<State>();
        let own = state.sent.as_ref().is_some_and(|s| s.session == session);
        if own && up && state.links == links {
            state.sent = None;
        }
    });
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
    if let Some((slug, said)) = &mut app.part_mut::<State>().pane.cloning
        && payload["slug"] == slug.as_str()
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
    let to = bot(app);
    let several = app.store.bots.len() > 1;

    let switch = chosen(app).map(|bot| {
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
        Some(bot) if several => tools.child(bot_menu(app, bot)),
        Some(_) => tools,
        None => tools.child(model(app, &picks(app))),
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
        .h(if chosen(app).is_some() { 42.2 } else { 41.0 })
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
        .px(12.0)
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
        .child(field)
}

/// The switch's bot, beside it where there are several.
fn bot_menu(app: &App, bot: &Bot) -> El {
    let look = app.look();
    let c = &look.c;
    let open = app.menu(BOT_MENU).cloned();
    if let Some(open) = &open {
        let entries = app.store.bots.iter().map(|b| {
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
fn model(app: &App, pick: &ModelPick) -> El {
    if let Some(picker) = app.draw(Place::StartModel(pick)) {
        return picker;
    }
    let id: String =
        serde_json::to_value(&pick.model).map_or_else(|_| String::new(), |v| v.as_str().unwrap_or_default().into());
    let models = state(app).models.get(&pick.harness.wire_name());
    let known = models.and_then(|all| all.iter().find(|m| m.id == pick.model));
    let label = match known {
        Some(model) => model.label.clone(),
        None if id.is_empty() => "Select Model".into(),
        None => id.rsplit('/').next().unwrap_or(&id).into(),
    };
    let effort = pick.effort.map(|effort| match effort {
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
        Effort::Xhigh => "Extra High",
        Effort::Ultra => "Ultra",
        Effort::Max => "Max",
    });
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

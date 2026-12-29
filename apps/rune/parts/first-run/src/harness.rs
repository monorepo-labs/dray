//! Which agent the bot runs on, then its provider and model, read the way the
//! composer's picker reads them (`HarnessStep`, `useHarnessChoice`). Only shown
//! with more than one agent signed in.

use std::collections::HashMap;

use rune::{Align, El, Icon, Key, Tx, col, icon, row, text};
use serde_json::from_value;
use ui_base::agents::{agent_label, agent_mark};
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::{Model, ModelId, default_model_for};
use ui_base::icons::{AgentIcon, provider_glyph};
use ui_base::shortlist::{by_provider, seed_stars, shortlist, stars};
use ui_base::store::LOCAL;
use ui_base::{App, json};
use ui_signin::{Account, accounts};

use crate::ID;
use crate::flow;
use crate::page::{COLOURS, FADE, body, button, face, headline, hint, hints, line, step, white};

/// The most models offered under one provider.
const MODELS_SHOWN: usize = 5;
/// `FX_PROVIDERS`.
const FX: [(&str, &str); 3] = [
    ("gateway", "Vercel AI Gateway"),
    ("codex", "Codex subscription"),
    ("grok", "Grok subscription"),
];
/// Subscriptions a provider's segment names by product.
const SUBSCRIPTIONS: [(&str, &str); 3] = [
    ("openai-codex", "ChatGPT"),
    ("anthropic", "Claude"),
    ("opencode", "OpenCode Go"),
];

/// What has been picked here, and what there is to pick from.
#[derive(Default)]
pub struct Picks {
    /// The agents whose models were asked for.
    asked: Vec<Harness>,
    lists: HashMap<Harness, Vec<Model>>,
    harness: Option<Harness>,
    models: HashMap<Harness, ModelId>,
    fx_provider: Option<String>,
    fx_busy: bool,
    /// Each switch numbered: a slower earlier one must not land over a later
    /// pick, and Done waits for the current one's model.
    fx_switch: u32,
}

/// A provider as its segment draws it.
#[derive(Clone, Debug, PartialEq)]
struct Provider<'a> {
    id: &'a str,
    label: String,
    /// Signed in by API key.
    key: bool,
}

#[derive(Debug)]
struct Choice<'a> {
    harness: Harness,
    model: ModelId,
    provider: Option<&'a str>,
    providers: Vec<Provider<'a>>,
    models: Vec<&'a Model>,
}

/// The model `harness` was last left on, else its default.
pub fn remembered(app: &App, harness: Harness) -> ModelId {
    let prefs = app.prefs.get("ade.composerPrefs");
    let model = prefs.and_then(|p| p["modelByHarness"][harness.wire_name()].as_str());
    model.map_or_else(|| default_model(harness), ModelId::new)
}

fn default_model(harness: Harness) -> ModelId {
    default_model_for(harness).unwrap_or_default()
}

/// A model the list has: the pick, else the agent's default (`usableModel`).
fn usable(list: &[Model], picked: ModelId, harness: Harness) -> ModelId {
    let has = |id: &ModelId| list.iter().any(|m| m.id == *id);
    let fallback = default_model(harness);
    if list.is_empty() || has(&picked) {
        picked
    } else if fallback.is_unset() || has(&fallback) {
        fallback
    } else {
        list[0].id.clone()
    }
}

/// Asks for the models of whichever agents are signed in, again as that moves.
pub fn follow(app: &mut App) {
    let ready = flow::ready(app);
    let picks = &mut flow::flow(app).picks;
    if ready.is_empty() || picks.asked == ready {
        return;
    }
    picks.asked = ready.clone();
    if picks.harness.is_none() {
        let prefs = app.prefs.get("ade.composerPrefs");
        let last = prefs.and_then(|p| from_value(p["harness"].clone()).ok());
        let last = last.unwrap_or(Harness::ClaudeCode);
        let first = if ready.contains(&last) { last } else { ready[0] };
        flow::flow(app).picks.harness = Some(first);
    }
    for harness in ready {
        read(app, harness, move |app, list| {
            let model = usable(list, remembered(app, harness), harness);
            flow::flow(app).picks.models.entry(harness).or_insert(model);
        });
    }
}

/// Reads `harness`'s models, stars what the composer would, then runs `then`.
fn read(app: &mut App, harness: Harness, then: impl FnOnce(&mut App, &[Model]) + Send + 'static) {
    let run = flow::flow(app).run;
    let args = json!({ "harness": harness });
    app.call_to(Some(LOCAL), "list_models", args, move |app, reply, _| {
        if flow::still(app, run).is_none() {
            return;
        }
        let list: Vec<Model> = reply.ok().and_then(|l| from_value(l).ok()).unwrap_or_default();
        seed_stars(app, harness, &list);
        then(app, &list);
        flow::flow(app).picks.lists.insert(harness, list);
    });
}

/// The models offered under `provider`: the composer's shortlist, or where
/// nothing there is starred (pi and OpenCode seed none), the provider's first few.
fn offered<'a>(
    app: &App,
    harness: Harness,
    list: &'a [Model],
    now: &ModelId,
    provider: Option<&str>,
) -> Vec<&'a Model> {
    let own = || list.iter().filter(|m| provider.is_none_or(|p| m.provider == p));
    let stars = stars(app, harness);
    let mut short: Vec<&Model> = shortlist(list, &stars, now);
    short.retain(|m| provider.is_none_or(|p| m.provider == p));
    let mut offered = if short.is_empty() { own().collect() } else { short };
    offered.truncate(MODELS_SHOWN);
    offered
}

/// A provider segment's words: fx's own name for its providers, the product for
/// a subscription, "<name> key" for one signed in by API key.
fn named<'a>(id: &'a str, account: Option<&Account>) -> Provider<'a> {
    let how = account.and_then(|a| a.auth_type.as_deref()).unwrap_or_default();
    let key = how.to_lowercase().contains("key");
    let product = SUBSCRIPTIONS.iter().find(|(own, _)| !key && *own == id);
    let label = match (product, account) {
        (Some((_, product)), _) => product.to_string(),
        (None, Some(account)) if key => format!("{} key", account.label),
        (None, Some(account)) => account.label.clone(),
        (None, None) => id.to_string(),
    };
    Provider { id, label, key }
}

fn choice(app: &App) -> Option<Choice<'_>> {
    let picks = &flow::shown(app)?.picks;
    let harness = picks.harness?;
    let list = picks.lists.get(&harness).map_or(&[][..], Vec::as_slice);
    let model = picks.models.get(&harness);
    let model = model.cloned().unwrap_or_else(|| default_model(harness));
    let (providers, provider): (Vec<_>, _) = if harness == Harness::Fx {
        let own = |(id, label): &(&'static str, &str)| Provider {
            id,
            label: label.to_string(),
            key: false,
        };
        let first = || list.first().map(|m| m.provider.as_str());
        (
            FX.iter().map(own).collect(),
            picks.fx_provider.as_deref().or_else(first),
        )
    } else {
        let agents = accounts::shown(app, ID).and_then(|a| a.agents.as_ref());
        let agent = agents.and_then(|all| all.iter().find(|a| a.harness == harness));
        let accounts = agent.map_or(&[][..], |a| &a.accounts);
        let account = |id: &str| accounts.iter().find(|a| a.provider.as_deref() == Some(id));
        let groups = by_provider(list);
        let on = list.iter().find(|m| m.id == model).map(|m| m.provider.as_str());
        let on = on.or(groups.first().map(|(p, _)| *p));
        (groups.iter().map(|(p, _)| named(p, account(p))).collect(), on)
    };
    Some(Choice {
        models: offered(app, harness, list, &model, provider),
        harness,
        model,
        provider,
        providers,
    })
}

fn pick_agent(app: &mut App, harness: Harness) {
    flow::flow(app).picks.harness = Some(harness);
}

fn pick_model(app: &mut App, harness: Harness, model: ModelId) {
    flow::flow(app).picks.models.insert(harness, model);
}

/// A new provider takes the first model its shortlist offers.
fn first_of(app: &App, harness: Harness, list: &[Model], provider: &str) -> ModelId {
    let offered = offered(app, harness, list, &ModelId::default(), Some(provider));
    offered.first().map(|m| m.id.clone()).unwrap_or_default()
}

fn pick_provider(app: &mut App, harness: Harness, provider: &str) {
    if harness != Harness::Fx {
        let list = flow::flow(app).picks.lists.get(&harness).cloned().unwrap_or_default();
        let first = first_of(app, harness, &list, provider);
        return pick_model(app, harness, first);
    }
    let flow = flow::flow(app);
    let (run, picks) = (flow.run, &mut flow.picks);
    picks.fx_switch += 1;
    picks.fx_provider = Some(provider.into());
    picks.fx_busy = true;
    let switch = picks.fx_switch;
    let current = move |app: &mut App| flow::still(app, run).is_some_and(|f| f.picks.fx_switch == switch);
    let (args, provider) = (json!({ "provider": provider }), provider.to_string());
    app.call_to(Some(LOCAL), "set_fx_provider", args, move |app, reply, _| {
        if !current(app) {
            return;
        }
        if reply.is_err() {
            let picks = &mut flow::flow(app).picks;
            (picks.fx_provider, picks.fx_busy) = (None, false);
            return;
        }
        let args = json!({ "harness": Harness::Fx });
        app.call_to(Some(LOCAL), "list_models", args, move |app, reply, _| {
            if !current(app) {
                return;
            }
            let list: Vec<Model> = reply.ok().and_then(|l| from_value(l).ok()).unwrap_or_default();
            seed_stars(app, Harness::Fx, &list);
            let first = first_of(app, Harness::Fx, &list, &provider);
            let picks = &mut flow::flow(app).picks;
            picks.lists.insert(Harness::Fx, list);
            picks.models.insert(Harness::Fx, first);
            picks.fx_busy = false;
        });
    });
}

fn turn(app: &mut App, by: i64) {
    let ready = flow::ready(app);
    if ready.is_empty() {
        return;
    }
    let now = flow::flow(app).picks.harness;
    let at = ready.iter().position(|h| Some(*h) == now).map_or(-1, |at| at as i64);
    pick_agent(app, ready[(at + by).rem_euclid(ready.len() as i64) as usize]);
}

fn done(app: &mut App, _: &mut Tx) {
    let Some(Choice { harness, model, .. }) = choice(app) else {
        return;
    };
    let flow = flow::flow(app);
    if flow.picks.fx_busy && harness == Harness::Fx {
        return;
    }
    flow.agent = Some((harness, model));
    flow::after_agent(app);
}

/// Whether it took `key`.
pub fn key(app: &mut App, key: &Key, tx: &mut Tx) -> bool {
    match key {
        Key::Left => turn(app, -1),
        Key::Right => turn(app, 1),
        Key::Enter => done(app, tx),
        _ => return false,
    }
    true
}

/// The ink of a segment, picked or not.
fn ink(picked: bool) -> rune::Color {
    white(if picked { 1.0 } else { 0.4 })
}

/// Brightens what is in the segment's own ink with the pointer over it.
fn lit(it: El, picked: bool) -> El {
    let it = it.motion(COLOURS);
    if picked {
        it
    } else {
        it.group_color(white(0.7)).group_motion(FADE, FADE)
    }
}

/// The vendor's mark for a provider, or a key for one signed in by API key.
/// fx's providers keep the composer's own marks.
fn mark(harness: Harness, provider: &Provider, picked: bool) -> Option<El> {
    let mark = drawn(harness, provider, picked)?;
    Some(if picked { mark } else { mark.opacity(0.45) })
}

fn drawn(harness: Harness, provider: &Provider, picked: bool) -> Option<El> {
    let glyph = |glyph| Some(lit(icon(glyph, 16.0).color(ink(picked)), picked));
    if harness == Harness::Fx {
        return glyph(provider_glyph(provider.id));
    }
    if provider.key {
        return glyph(&KEY);
    }
    let vendor = match provider.id {
        id if id.starts_with("openai") => Harness::Codex,
        "anthropic" => Harness::ClaudeCode,
        "opencode" => Harness::OpenCode,
        "xai" => Harness::Grok,
        _ => return None,
    };
    let mark = AgentIcon::new(vendor).brand().el(16.0, ink(picked));
    // Claude's keeps its own colour.
    Some(if vendor == Harness::ClaudeCode {
        mark
    } else {
        lit(mark, picked)
    })
}

fn pick_row(label: &'static str, segments: impl IntoIterator<Item = El>) -> El {
    let label = text(label)
        .font(line(13.0, 18.0))
        .color(white(0.3))
        .w(72.0)
        .align(Align::End)
        .shrink_by(0.0);
    row()
        .items_center()
        .gap(16.0)
        .child(label)
        .child(row().min_w(0.0).shrink_by(1.0).gap(4.0).children(segments))
}

fn segment(
    key: String,
    (label, picked): (&str, bool),
    mark: Option<El>,
    act: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let said = text(label.to_string())
        .font(line(15.0, 20.0))
        .color(ink(picked))
        .align(Align::Center)
        .min_w(0.0)
        .shrink_by(1.0)
        .wrap();
    let segment = button(key, label, act)
        .h(36.0)
        .px(16.0)
        .gap(8.0)
        .radius(10.0)
        .items_center()
        .min_w(0.0)
        .shrink_by(1.0)
        .hover_group()
        .fill(white(if picked { 0.1 } else { 0.0 }))
        .motion(COLOURS);
    segment.children(mark).child(lit(said, picked))
}

/// The step, `t` seconds in.
pub fn page(app: &App, t: f32) -> Option<El> {
    let it = flow::shown(app)?;
    let Choice {
        harness,
        model,
        provider,
        providers,
        models,
    } = choice(app)?;
    let lead = format!("{}’s ready.", it.bot_name());
    let head = row()
        .h(40.0)
        .items_center()
        .gap(16.0)
        .child(face(app, &it.avatar, 40.0, "small", false))
        .child(headline(app, &lead, "Which harness should I run on?"));
    let agents = flow::ready(app).into_iter().map(|h| {
        let picked = h == harness;
        let tile = row().size(64.0, 64.0).radius(16.0).center();
        let tile = tile.fill(white(if picked { 0.1 } else { 0.0 })).motion(COLOURS);
        let mark = agent_mark(app, h, 28.0, white(1.0))
            .opacity(if picked { 1.0 } else { 0.45 })
            .opacity_motion(FADE)
            .animated_changes()
            .frame_motion(rune::Anim::INSTANT);
        let label = agent_label(app, h).to_string();
        let act = move |app: &mut App, _: &mut Tx| pick_agent(app, h);
        let said = text(label.clone())
            .font(line(13.0, 18.0))
            .color(white(if picked { 1.0 } else { 0.4 }))
            .align(Align::Center)
            .wrap();
        let column = col()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(tile.child(mark))
            .child(said);
        button(format!("agent/{}", h.wire_name()), &label, act)
            .w(88.0)
            .child(column)
    });
    let provider_row = (providers.len() > 1).then(|| {
        let segments = providers.iter().map(|p| {
            let id = p.id.to_string();
            let act = move |app: &mut App, _: &mut Tx| pick_provider(app, harness, &id);
            let on = provider == Some(p.id);
            segment(format!("provider/{}", p.id), (&p.label, on), mark(harness, p, on), act)
        });
        pick_row("Provider", segments)
    });
    let model_row = (!models.is_empty()).then(|| {
        let segments = models.iter().map(|m| {
            let id = m.id.clone();
            let act = move |app: &mut App, _: &mut Tx| pick_model(app, harness, id.clone());
            segment(format!("model/{}", m.id), (&m.label, m.id == model), None, act)
        });
        pick_row("Model", segments)
    });
    let body = body()
        .child(head)
        .child(row().mt(48.0).gap(16.0).children(agents))
        .child(
            col()
                .max_w(app.window.get().size.0 - 16.0)
                .mt(40.0)
                .min_h(84.0)
                .gap(12.0)
                .children(provider_row)
                .children(model_row),
        );
    let keys = hints([hint(&["←", "→"], "Harness"), hint(&["↵"], "Done").does(done)]);
    Some(step(crate::page::rise(body, t), keys, None))
}

/// Lucide's key, in the lighter stroke this page draws it with.
static KEY: Icon = Icon::svg(
    "first-run-key",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"/><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"/></svg>"##,
);

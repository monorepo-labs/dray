//! The reader's shortlist of models, which is what a picker draws and ⇧Tab steps
//! through (`lib/starredModels.ts`).
//!
//! Kept per agent: ids repeat across them, and one flat list let a star in one
//! picker change another's.

use std::collections::HashMap;

use dray_core::harness::Harness;
use dray_core::models::{Model, ModelId, default_model_for};
use serde_json::json;

use crate::App;

const STARS: &str = "ade.starredModelsByHarness";
/// The one list pi and fx shared before stars were kept per agent. Theirs until
/// each writes its own.
const OLD_STARS: &str = "ade.starredModels";
/// Which agents and fx providers have had their defaults starred.
const SEEDED: &str = "ade.fxStarsSeeded";
/// Every row each list has shown, so one that appears later can be told from one
/// the reader saw and left alone.
const OFFERED: &str = "ade.offeredModels";

fn read<T: serde::de::DeserializeOwned + Default>(app: &App, key: &str) -> T {
    let kept = app.prefs.get(key).cloned();
    kept.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// The models starred for `agent`.
pub fn stars(app: &App, agent: Harness) -> Vec<ModelId> {
    let mut all: HashMap<String, Vec<ModelId>> = read(app, STARS);
    all.remove(&agent.wire_name()).unwrap_or_else(|| match agent {
        Harness::Pi | Harness::Fx => read(app, OLD_STARS),
        _ => Vec::new(),
    })
}

fn set_stars(app: &mut App, agent: Harness, stars: Vec<ModelId>) {
    let mut all: HashMap<String, Vec<ModelId>> = read(app, STARS);
    all.insert(agent.wire_name(), stars);
    app.prefs.set(STARS, json!(all));
}

/// Stars `model`, or takes its star off.
pub fn toggle_star(app: &mut App, agent: Harness, model: &ModelId) {
    let mut stars = stars(app, agent);
    match stars.iter().position(|s| s == model) {
        Some(at) => drop(stars.remove(at)),
        None => stars.push(model.clone()),
    }
    set_stars(app, agent, stars);
}

/// The marker a seeding is kept under: fx's per provider, the rest per agent,
/// and spelled apart since fx has providers named `codex` and `grok` too.
fn seed_key(agent: Harness, provider: &str) -> String {
    match agent {
        Harness::Fx => provider.into(),
        _ => format!("harness:{}", agent.wire_name()),
    }
}

/// The rows starred before the reader has starred any. An agent of many
/// providers gets none, Dray having no word on which to work with, bar fx.
fn default_stars(agent: Harness, provider: &str, models: &[Model]) -> Vec<ModelId> {
    use Harness::*;
    let fx: &[&str] = match provider {
        "gateway" => &["gpt-5.6-sol", "grok-4.6", "claude-opus-5"],
        "codex" => &["gpt-6-astra", "gpt-5.6-sol"],
        "grok" => &["grok-4.6"],
        _ => &[],
    };
    // The gateway names a model `openai/gpt-5.6-sol`, fx's own providers the
    // same one bare.
    let named = |id: &ModelId| id.as_str().rsplit('/').next().is_some_and(|last| fx.contains(&last));
    let starred = |m: &&Model| match agent {
        Pi | Omp | OpenCode | Acp(_) => false,
        Fx => named(&m.id),
        _ => !m.secondary,
    };
    models.iter().filter(starred).map(|m| m.id.clone()).collect()
}

/// What a list landing owes the shortlist. A row the defaults name is starred
/// the first time it is offered and only then, so a model published later gets
/// there and one the reader turned off stays off.
fn owed(
    agent: Harness,
    provider: &str,
    models: &[Model],
    starred: &[ModelId],
    offered: Option<&[ModelId]>,
    seeded: bool,
) -> Vec<ModelId> {
    let mut add = match offered {
        // A reader who starred something before the marker existed has their list.
        _ if !seeded && models.iter().any(|m| starred.contains(&m.id)) => Vec::new(),
        _ if !seeded => default_stars(agent, provider, models),
        Some(seen) => {
            let mut add = default_stars(agent, provider, models);
            add.retain(|id| !seen.contains(id));
            add
        }
        // Seeded before rows were recorded: any other may be one turned down.
        None => {
            let own = default_model_for(agent);
            let own = models.iter().filter(|m| Some(&m.id) == own.as_ref() && !m.secondary);
            own.map(|m| m.id.clone()).collect()
        }
    };
    add.retain(|id| !starred.contains(id));
    add
}

/// Stars what a list that just landed owes the shortlist, and records it. Costs
/// a few reads where there is nothing to do.
pub fn seed_stars(app: &mut App, agent: Harness, models: &[Model]) {
    let Some(first) = models.first() else { return };
    let key = seed_key(agent, &first.provider);
    let mut seeded: Vec<String> = read(app, SEEDED);
    let mut offered: HashMap<String, Vec<ModelId>> = read(app, OFFERED);
    let mut stars = stars(app, agent);
    let was = offered.get(&key);
    let done = seeded.contains(&key);
    let add = owed(agent, &first.provider, models, &stars, was.map(Vec::as_slice), done);
    if !done {
        seeded.push(key.clone());
        app.prefs.set(SEEDED, seeded);
    }
    let new = |id: &&ModelId| !was.is_some_and(|was| was.contains(id));
    let new: Vec<_> = models.iter().map(|m| &m.id).filter(new).cloned().collect();
    if was.is_none() || !new.is_empty() {
        offered.entry(key).or_default().extend(new);
        app.prefs.set(OFFERED, json!(offered));
    }
    if !add.is_empty() {
        stars.extend(add);
        set_stars(app, agent, stars);
    }
}

/// The rows a picker draws: the starred ones in the list's own order, and the
/// one in use whether or not it is.
pub fn shortlist<'a>(models: &'a [Model], stars: &[ModelId], current: &ModelId) -> Vec<&'a Model> {
    let drawn = |m: &&Model| stars.contains(&m.id) || m.id == *current;
    models.iter().filter(drawn).collect()
}

/// The models under their provider, in the order the list arrived in.
pub fn by_provider<'a>(models: impl IntoIterator<Item = &'a Model>) -> Vec<(&'a str, Vec<&'a Model>)> {
    let mut groups: Vec<(&str, Vec<&Model>)> = Vec::new();
    for model in models {
        match groups.iter_mut().find(|(provider, _)| *provider == model.provider) {
            Some((_, group)) => group.push(model),
            None => groups.push((&model.provider, vec![model])),
        }
    }
    groups
}

/// Whether a search finds `model`, by its name, its provider or the id under it.
pub fn matches_query(model: &Model, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&q);
    has(&model.label) || has(&model.provider) || has(model.id.as_str())
}

/// `starredModels.test.ts`, case for case.
#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, secondary: bool) -> Model {
        let (provider, label) = id.split_once('/').unwrap_or((id, id));
        let row = json!({
            "id": id, "label": label, "arg": label, "efforts": [], "defaultEffort": null,
            "provider": provider, "secondary": secondary, "supportsFast": false,
        });
        serde_json::from_value(row).expect("a model")
    }

    fn models(of: &[&str]) -> Vec<Model> {
        of.iter().map(|id| model(id, false)).collect()
    }

    fn ids(of: &[&str]) -> Vec<ModelId> {
        of.iter().map(|id| ModelId::new(*id)).collect()
    }

    const XAI: &str = "xai/grok-4.6";
    const SPARK: &str = "openai-codex/gpt-5.3-codex-spark";
    const SOL: &str = "openai-codex/gpt-5.6-sol";

    fn drawn(list: &[&str], stars: &[&str], current: &str) -> Vec<String> {
        let list = models(list);
        let short = shortlist(&list, &ids(stars), &ModelId::new(current));
        short.iter().map(|m| m.id.to_string()).collect()
    }

    #[test]
    fn draws_the_starred_models_in_the_lists_order_and_the_one_in_use() {
        assert_eq!(drawn(&[XAI, SPARK, SOL], &[SOL, XAI], ""), [XAI, SOL]);
        assert_eq!(drawn(&[XAI, SPARK, SOL], &[SOL], SPARK), [SPARK, SOL]);
        assert_eq!(drawn(&[XAI], &[XAI, "gone/model"], ""), [XAI], "nobody serves it now");
        assert!(drawn(&[XAI, SPARK], &[], "").is_empty());
    }

    #[test]
    fn gathers_each_provider_once_in_the_order_the_list_arrived_in() {
        let list = models(&[SPARK, XAI, SOL]);
        let groups = by_provider(&list);
        assert_eq!(groups.iter().map(|g| g.0).collect::<Vec<_>>(), ["openai-codex", "xai"]);
        assert_eq!(
            groups[0].1.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            [SPARK, SOL]
        );
    }

    #[test]
    fn default_stars_match_a_whole_id_and_a_last_segment_alike() {
        let of = |agent, provider, list: &[Model]| default_stars(agent, provider, list);
        let gateway = ["openai/gpt-5.6-sol", "spacexai/grok-4.6"];
        assert_eq!(of(Harness::Fx, "gateway", &models(&gateway)), ids(&gateway));
        assert_eq!(of(Harness::Fx, "grok", &models(&["grok-4.6"])), ids(&["grok-4.6"]));
        assert!(of(Harness::Fx, "codex", &models(&[SPARK])).is_empty());
        let both = models(&["gpt-5.6-sol", SPARK]);
        assert_eq!(of(Harness::Fx, "codex", &both), ids(&["gpt-5.6-sol"]));
        assert!(of(Harness::Fx, "nobody", &both).is_empty());
        let claude = [model("fable", false), model("opus", false), model("haiku", true)];
        for agent in [Harness::ClaudeCode, Harness::Codex] {
            assert_eq!(of(agent, "", &claude), ids(&["fable", "opus"]));
        }
        assert!(of(Harness::Pi, "xai", &models(&[XAI])).is_empty());
    }

    #[test]
    fn a_landing_list_stars_a_default_the_first_time_it_is_offered() {
        let codex = |list: &[Model], starred: &[&str], offered: Option<&[&str]>, seeded| {
            let offered = offered.map(ids);
            owed(Harness::Codex, "", list, &ids(starred), offered.as_deref(), seeded)
        };
        let (astra, sol, newest) = ("gpt6_astra", "gpt-6-sol", "gpt-6.2-sol");
        let luna = || model("gpt-6-luna", true);
        let mut list = models(&[astra, sol]);
        list.push(luna());
        assert_eq!(codex(&list, &[], None, false), ids(&[astra, sol]), "the first landing");
        list.insert(0, model(newest, false));
        let was: &[&str] = &[astra, sol, "gpt-6-luna"];
        assert_eq!(
            codex(&list, &[astra], Some(was), true),
            ids(&[newest]),
            "6 Sol was turned down"
        );
        assert!(codex(&[luna()], &[astra], Some(&[astra]), true).is_empty());
        // Seeded before rows were recorded: the default alone.
        assert_eq!(
            codex(&models(&[newest, astra, sol]), &[astra], None, true),
            ids(&[newest])
        );
        assert!(codex(&models(&[astra, sol]), &[], None, true).is_empty());
        assert!(codex(&models(&[astra]), &[astra], Some(&[]), true).is_empty());
        assert!(owed(Harness::Pi, "xai", &models(&[XAI]), &[], Some(&[]), true).is_empty());
    }

    #[test]
    fn keeps_each_agents_stars_apart() {
        let mut app = App::bare();
        app.prefs
            .set(STARS, json!({ "grok": ["grok-4.6"], "fx": ["grok-4.7"] }));
        app.prefs.set(OLD_STARS, json!(["old"]));
        assert_eq!(stars(&app, Harness::Grok), ids(&["grok-4.6"]));
        assert_eq!(stars(&app, Harness::Fx), ids(&["grok-4.7"]));
        assert_eq!(stars(&app, Harness::Pi), ids(&["old"]), "until it writes its own");
        assert!(stars(&app, Harness::Codex).is_empty());
        toggle_star(&mut app, Harness::Pi, &ModelId::new("new"));
        toggle_star(&mut app, Harness::Pi, &ModelId::new("old"));
        assert_eq!(stars(&app, Harness::Pi), ids(&["new"]));
        assert_eq!(seed_key(Harness::Fx, "codex"), "codex");
        assert_eq!(seed_key(Harness::Codex, ""), "harness:codex");
    }

    #[test]
    fn a_search_reads_the_label_the_provider_and_the_id() {
        let sol = model(SOL, false);
        for (query, found) in [
            ("", true),
            ("   ", true),
            ("SOL", true),
            ("openai", true),
            ("openai-codex/gpt-5.6", true),
            ("grok", false),
        ] {
            assert_eq!(matches_query(&sol, query), found, "{query:?}");
        }
    }

    #[test]
    fn seeds_and_records_the_stars_once() {
        let mut app = App::bare();
        let list = [model("anthropic/opus", false), model("anthropic/haiku", true)];
        seed_stars(&mut app, Harness::ClaudeCode, &list);
        assert_eq!(stars(&app, Harness::ClaudeCode), ids(&["anthropic/opus"]));
        assert_eq!(app.prefs.get(SEEDED), Some(&json!(["harness:claude_code"])));
        let shown = json!({ "harness:claude_code": ["anthropic/opus", "anthropic/haiku"] });
        assert_eq!(app.prefs.get(OFFERED), Some(&shown));
        toggle_star(&mut app, Harness::ClaudeCode, &ModelId::new("anthropic/opus"));
        seed_stars(&mut app, Harness::ClaudeCode, &list);
        assert!(stars(&app, Harness::ClaudeCode).is_empty(), "taken off for good");
    }
}

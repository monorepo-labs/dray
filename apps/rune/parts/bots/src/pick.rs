//! What a new bot's chat runs on: the new-task composer's pick, read from where
//! both apps keep it. `pickers` takes this over with `lib/model.ts` and
//! `lib/fastMode.ts` (PARTS.md, "pickers").

use rune::Tx;
use serde_json::{Value, json};
use ui_base::cloud::LOCAL;
use ui_base::dray_core::models::{Effort, Model, ModelId};
use ui_base::dray_core::session::Harness;
use ui_base::{App, ModelPick};

use crate::server::{CLOUD, call};

/// The model an agent starts on. Empty for one of many providers', whose own
/// settings name it.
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

fn prefs(app: &App) -> &Value {
    app.prefs.get("ade.composerPrefs").unwrap_or(&Value::Null)
}

/// `ade.composerPrefs` as it stands, before any list says what can run.
pub fn pick(app: &App) -> ModelPick {
    let prefs = prefs(app);
    let harness = serde_json::from_value(prefs["harness"].clone()).unwrap_or(Harness::ClaudeCode);
    let key = json!(harness);
    let own = key.as_str().and_then(|h| prefs["modelByHarness"][h].as_str());
    let model = own.unwrap_or(default_model(harness));
    ModelPick {
        harness,
        effort: effort_of(prefs, model),
        model: model_id(model),
        fast: prefs["fast"] == true,
    }
}

fn effort_of(prefs: &Value, model: &str) -> Option<Effort> {
    serde_json::from_value(prefs["effortByModel"][model].clone()).ok()
}

/// [`pick`], narrowed to what `server` can run, as the composer sends it.
pub fn usable_pick(
    app: &mut App,
    server: &str,
    tx: &mut Tx,
    then: impl FnOnce(&mut App, ModelPick, &mut Tx) + Send + 'static,
) {
    let (pick, prefs) = (pick(app), prefs(app).clone());
    let args = json!({ "harness": pick.harness });
    let at = if server == CLOUD { LOCAL } else { server };
    call(app, at, "list_models", args, tx, move |app, reply, tx| {
        // One that will not say leaves the pick standing.
        let models: Option<Vec<Model>> = reply.ok().and_then(|list| serde_json::from_value(list).ok());
        then(app, narrow(pick, &prefs, &models.unwrap_or_default()), tx);
    });
}

fn narrow(mut pick: ModelPick, prefs: &Value, models: &[Model]) -> ModelPick {
    pick.model = model_id(&usable_model(models, pick.model.as_str(), pick.harness));
    let model = models.iter().find(|m| m.id == pick.model);
    let remembered = effort_of(prefs, pick.model.as_str());
    pick.effort = match model {
        Some(model) => usable_effort(model, remembered),
        None => remembered,
    };
    pick.fast &= match pick.harness {
        Harness::ClaudeCode | Harness::Codex | Harness::Grok => model.is_some_and(|m| m.supports_fast),
        // It can run with no model named, and its own default has a faster tier.
        Harness::Fx => model.is_none_or(|m| m.supports_fast),
        _ => false,
    };
    pick
}

/// The model to run: the pick where the list has it, else the agent's default.
/// An empty list has not arrived, so the pick stands.
fn usable_model(models: &[Model], picked: &str, harness: Harness) -> String {
    let has = |id: &str| models.iter().any(|m| m.id.as_str() == id);
    let fallback = default_model(harness);
    // fx lists one provider at a time, so a pick missing there says little.
    if models.is_empty() || has(picked) || harness == Harness::Fx {
        picked.into()
    } else if fallback.is_empty() || has(fallback) {
        fallback.into()
    } else {
        models[0].id.as_str().into()
    }
}

/// The first the model offers of the pick, its own default and the app's, else
/// its top rung. `None` for a model that takes no effort.
fn usable_effort(model: &Model, remembered: Option<Effort>) -> Option<Effort> {
    let wanted = [remembered, model.default_effort, Some(Effort::High)];
    let offered = wanted.into_iter().flatten().find(|e| model.efforts.contains(e));
    offered.or(model.efforts.last().copied())
}

/// `model.test.ts` and `fastMode.test.ts`, for the cases these reach.
#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, efforts: &[Effort], default: Option<Effort>, fast: bool) -> Model {
        let row = json!({
            "id": id, "label": id, "arg": id, "efforts": efforts, "defaultEffort": default, "supportsFast": fast,
        });
        serde_json::from_value(row).expect("a model")
    }

    fn models(ids: &[&str]) -> Vec<Model> {
        ids.iter().map(|id| model(id, &[], None, false)).collect()
    }

    #[test]
    fn repairs_a_pick_the_agent_cannot_run() {
        let (codex, claude) = (models(&["gpt6_astra", "gpt55"]), models(&["fable", "opus", "haiku"]));
        assert_eq!(usable_model(&codex, "gpt55", Harness::Codex), "gpt55");
        assert_eq!(usable_model(&codex, "haiku", Harness::Codex), "gpt6_astra");
        assert_eq!(usable_model(&claude, "gpt55", Harness::ClaudeCode), "opus");
        assert_eq!(usable_model(&[], "haiku", Harness::Codex), "haiku");
    }

    #[test]
    fn leaves_an_agent_of_many_providers_to_its_own_settings() {
        let claude = models(&["fable", "opus", "haiku"]);
        assert_eq!(usable_model(&claude, "", Harness::ClaudeCode), "opus");
        assert_eq!(usable_model(&claude, "", Harness::Pi), "");
        assert_eq!(usable_model(&[], "", Harness::Pi), "");
        assert_eq!(usable_model(&claude, "gpt55", Harness::Pi), "");
    }

    #[test]
    fn lands_on_an_effort_the_model_offers() {
        use Effort::{High, Low, Max, Medium, Ultra, Xhigh};
        let luna = [Low, Medium, High, Xhigh, Max];
        let effort = |efforts: &[Effort], default, picked| usable_effort(&model("m", efforts, default, false), picked);
        assert_eq!(effort(&luna, None, Some(High)), Some(High));
        assert_eq!(effort(&luna, None, Some(Ultra)), Some(High));
        assert_eq!(effort(&[Low, Medium], None, Some(Ultra)), Some(Medium));
        assert_eq!(effort(&luna, Some(Low), Some(Ultra)), Some(Low));
        assert_eq!(effort(&[], None, Some(High)), None);
    }

    #[test]
    fn sends_fast_only_where_it_can_be_honoured() {
        let all = [model("opus", &[], None, true), model("haiku", &[], None, false)];
        let fast = |harness, id: &str, models: &[Model], fast| {
            let pick = ModelPick {
                harness,
                model: model_id(id),
                effort: None,
                fast,
            };
            narrow(pick, &Value::Null, models).fast
        };
        assert!(fast(Harness::ClaudeCode, "opus", &all, true));
        assert!(!fast(Harness::ClaudeCode, "haiku", &all, true));
        assert!(!fast(Harness::Pi, "opus", &all, true));
        assert!(!fast(Harness::ClaudeCode, "opus", &all, false));
        assert!(!fast(Harness::ClaudeCode, "opus", &[], true));
        assert!(fast(Harness::Fx, "", &[], true));
        assert!(!fast(Harness::Codex, "", &[], true));
    }
}

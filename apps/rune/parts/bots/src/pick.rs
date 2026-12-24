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
    let (mut pick, prefs) = (pick(app), prefs(app).clone());
    let args = json!({ "harness": pick.harness });
    let at = if server == CLOUD { LOCAL } else { server };
    let at_home = at == LOCAL;
    call(app, at, "list_models", args, tx, move |app, reply, tx| {
        // One that will not say leaves the pick standing.
        let models: Option<Vec<Model>> = reply.ok().and_then(|list| serde_json::from_value(list).ok());
        let models = models.unwrap_or_default();
        // Another server's fx has a provider of its own, which these say nothing of.
        if pick.harness == Harness::Fx && at_home {
            let saved = |key| app.prefs.get(key).unwrap_or(&Value::Null);
            let (lists, picks) = (saved("ade.fxModels"), saved("ade.fxModelPick"));
            pick.model = model_id(fx_model(&models, pick.model.as_str(), lists, picks));
        } else {
            pick.model = model_id(&usable_model(&models, pick.model.as_str(), pick.harness));
        }
        then(app, narrow(pick, &prefs, &models), tx);
    });
}

/// The effort and fast mode `pick`'s model can run at.
fn narrow(mut pick: ModelPick, prefs: &Value, models: &[Model]) -> ModelPick {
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
    if models.is_empty() || has(picked) {
        picked.into()
    } else if fallback.is_empty() || has(fallback) {
        fallback.into()
    } else {
        models[0].id.as_str().into()
    }
}

/// `landedFxModel`: fx lists one provider at a time, so a pick missing from the
/// list stands where another provider's saved list has it. Else it is the model
/// this provider was last left on, or none, for fx to choose.
fn fx_model<'a>(models: &[Model], picked: &'a str, lists: &Value, picks: &'a Value) -> &'a str {
    let has = |id: &str| models.iter().any(|m| m.id.as_str() == id);
    let lists = lists.as_object().into_iter().flat_map(|lists| lists.values());
    let mut known = lists.filter_map(Value::as_array).flatten();
    if models.is_empty() || has(picked) || (!picked.is_empty() && known.any(|m| m["id"] == picked)) {
        return picked;
    }
    let last = picks[models[0].provider.as_str()].as_str();
    last.filter(|id| has(id)).unwrap_or_default()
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
    fn fx_goes_back_to_the_model_its_provider_was_left_on() {
        let mut codex = models(&["sol", "luna"]);
        codex.iter_mut().for_each(|m| m.provider = "codex".into());
        let lists = json!({ "gateway": [{ "id": "anthropic/fable" }], "codex": [{ "id": "sol" }] });
        let picks = json!({ "codex": "luna" });
        assert_eq!(fx_model(&codex, "sol", &lists, &picks), "sol");
        assert_eq!(fx_model(&codex, "anthropic/fable", &lists, &picks), "anthropic/fable");
        assert_eq!(fx_model(&codex, "gone", &lists, &picks), "luna");
        assert_eq!(fx_model(&codex, "", &lists, &picks), "luna");
        assert_eq!(fx_model(&codex, "gone", &Value::Null, &Value::Null), "");
        assert_eq!(fx_model(&codex, "gone", &lists, &json!({ "codex": "gone too" })), "");
        assert_eq!(fx_model(&[], "gone", &lists, &picks), "gone");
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

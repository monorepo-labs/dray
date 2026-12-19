//! Which models omp can run here, asked of omp.
//!
//! pi's reason applies: the list follows the reader's providers, so a
//! throwaway `omp --mode rpc` is spawned and asked. Unlike pi, each row names
//! its own effort ladder (`thinking.efforts`), so one request answers the
//! whole picker with no `set_model` per row.

use crate::harness::ProbeCache;
use crate::models::{Effort, Model, ModelId};
use anyhow::Result;
use serde_json::Value;
use std::sync::LazyLock;
use std::time::Duration;

use crate::harness::pi::rpc::HANDSHAKE_TIMEOUT;

/// Expiring for pi's reason: a provider signed into while Dray is open is the
/// one a reader then wants in the list.
const FRESH_FOR: Duration = Duration::from_secs(120);

static CACHE: LazyLock<ProbeCache<Vec<Model>>> = LazyLock::new(|| ProbeCache::new(FRESH_FOR));

/// Every model omp reports, newest answer or a cached one. Empty on failure,
/// which the picker draws as its own empty state.
pub async fn list() -> Vec<Model> {
    CACHE.get_or_probe("", probe).await.unwrap_or_else(|err| {
        eprintln!("[omp models] {err:#}");
        Vec::new()
    })
}

/// The model with this id from omp's last answer; `None` for the unset
/// sentinel, where omp picks for itself.
///
/// An id the answer doesn't hold, a list that failed or timed out among them,
/// still names its model: a `None` here spawned omp with no `--model` and no
/// `--thinking`, on omp's own default, under a chat naming the pick (#2339).
pub async fn find(id: &ModelId) -> Option<Model> {
    if id.is_unset() {
        return None;
    }
    list().await.into_iter().find(|m| &m.id == id).or_else(|| from_id(id))
}

/// A model read off its own id, `provider/id`, with no row to describe it.
/// The ladder is every level omp's `--thinking` takes, so the picked effort
/// is passed on and omp, which knows the model, settles it.
fn from_id(id: &ModelId) -> Option<Model> {
    let (provider, arg) = id.as_str().split_once('/')?;
    if provider.is_empty() || arg.is_empty() {
        return None;
    }
    Some(Model {
        id: id.clone(),
        label: arg.rsplit('/').next().unwrap_or(arg).to_string(),
        efforts: vec![Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max],
        default_effort: None,
        arg: arg.to_string(),
        provider: provider.to_string(),
        accepts_images: true,
        secondary: false,
        supports_fast: false,
    })
}

/// omp's last answer while still fresh, never spawning to find out.
pub fn cached() -> Option<Vec<Model>> {
    CACHE.peek("")
}

/// Drops the cached answer, so the next read asks omp again.
pub fn forget() {
    CACHE.forget();
}

async fn probe() -> Result<Vec<Model>> {
    let (mut child, client) = super::spawn_probe(None, "models").await?;
    let listed = client
        .request_within("get_available_models", Value::Null, HANDSHAKE_TIMEOUT)
        .await;
    crate::harness::pi::shutdown(&mut child, &client).await;
    Ok(read_rows(&listed?))
}

fn read_rows(data: &Value) -> Vec<Model> {
    data.get("models")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(row_to_model).collect())
        .unwrap_or_default()
}

/// One row, named `provider/id` like pi's: a gateway serves `anthropic/…`
/// under its own provider, so the id alone says nothing about who runs it.
fn row_to_model(row: &Value) -> Option<Model> {
    let id = row.get("id").and_then(Value::as_str)?;
    let provider = row.get("provider").and_then(Value::as_str)?;

    Some(Model {
        id: ModelId::new(format!("{provider}/{id}")),
        label: row.get("name").and_then(Value::as_str).unwrap_or(id).to_string(),
        efforts: efforts(row),
        // omp has its own default per model, configured on its side.
        default_effort: None,
        arg: id.to_string(),
        provider: provider.to_string(),
        accepts_images: match row.get("input").and_then(Value::as_array) {
            Some(kinds) => kinds.iter().any(|k| k.as_str() == Some("image")),
            None => true,
        },
        secondary: false,
        // omp has fast modes (`set_fast_mode`), not yet offered here.
        supports_fast: false,
    })
}

/// The row's own ladder. `minimal` has no place on Dray's and is dropped, as
/// pi's is; a row with no `thinking` is a model that does not reason.
fn efforts(row: &Value) -> Vec<Effort> {
    row.pointer("/thinking/efforts")
        .and_then(Value::as_array)
        .map(|levels| levels.iter().filter_map(Value::as_str).filter_map(Effort::from_arg).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn captured() -> Vec<Model> {
        let answer: Value = serde_json::from_str(include_str!("fixtures/models.json")).unwrap();
        read_rows(&answer["data"])
    }

    #[test]
    fn reads_each_rows_own_ladder() {
        let models = captured();
        let flash = models.iter().find(|m| m.id.as_str() == "vercel-ai-gateway/alibaba/qwen3.7-flash").unwrap();
        assert_eq!(flash.arg, "alibaba/qwen3.7-flash");
        assert_eq!(flash.provider, "vercel-ai-gateway");
        assert_eq!(flash.label, "Qwen 3.7 Flash");
        assert_eq!(flash.efforts, vec![Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh]);
        assert!(flash.accepts_images);

        let haiku = models.iter().find(|m| m.arg == "anthropic/claude-haiku-5.5").unwrap();
        assert_eq!(haiku.efforts.last(), Some(&Effort::Max));
    }

    #[test]
    fn an_id_with_no_row_still_names_its_provider_and_model() {
        let model = from_id(&ModelId::new("vercel-ai-gateway/google/gemini-2.5-flash-lite")).unwrap();
        assert_eq!(model.provider, "vercel-ai-gateway");
        assert_eq!(model.arg, "google/gemini-2.5-flash-lite");
        assert_eq!(crate::models::resolve_effort(&model, Some(Effort::Low)), Some(Effort::Low));
        assert!(from_id(&ModelId::new("opus")).is_none());
        assert!(from_id(&ModelId::new("/x")).is_none());
    }

    #[test]
    fn a_model_that_does_not_reason_has_no_ladder_and_text_only_takes_no_images() {
        let models = captured();
        let coder = models.iter().find(|m| m.arg == "alibaba/qwen3-coder-plus").unwrap();
        assert!(coder.efforts.is_empty());
        assert!(!coder.accepts_images);
    }
}

//! Which models Antigravity can run here, asked of `agy models`.
//!
//! agy lists one row per model *and* thinking level
//! (`gemini-4-hydrogen-low\tGemini 4 Hydrogen (Low)`), while its ACP session
//! takes the two apart: a `model` option naming `gemini-4-hydrogen` and a
//! `thought_level` option for the level. So the rows are folded into one model
//! each, its levels becoming the effort ladder. Measured on 1.5.26.
//!
//! The table below is the fallback, for a machine with no `agy` or one signed
//! out: `agy models` then prints "Please sign in" and exits non-zero.

use crate::harness::{Harness, ProbeCache};
use crate::models::{default_model_for, Effort, Model, ModelId};
use anyhow::{bail, Context, Result};
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;
use tokio::process::Command;

/// Kept for the life of the process. A sign-in or plan change is what moves the
/// list, and [`forget`] is called on both.
static CACHE: LazyLock<ProbeCache<Vec<Model>>> = LazyLock::new(|| ProbeCache::new(Duration::MAX));

/// The level agy itself starts a session on, measured: `currentValue` of
/// `thought_level` on a fresh `session/new` is `high`.
const AGY_DEFAULT: Effort = Effort::High;

/// Every model agy lists for this account, or the table where it cannot answer.
pub async fn list() -> Vec<Model> {
    CACHE.get_or_probe("", probe).await.unwrap_or_else(|err| {
        eprintln!("[antigravity models] {err:#}");
        fallback()
    })
}

/// The model with this id, from what agy last reported or the table. An id
/// neither names is taken as written, so a model Google ships after this build
/// still spawns; a Claude alias comes back `None`.
pub async fn find(id: &ModelId) -> Option<Model> {
    if id.is_unset() {
        return None;
    }
    let listed = list().await;
    if let Some(model) = listed.into_iter().chain(fallback()).find(|m| &m.id == id) {
        return Some(model);
    }
    crate::models::find_model(id).is_none().then(|| Model {
        id: id.clone(),
        label: id.to_string(),
        efforts: Vec::new(),
        default_effort: None,
        arg: id.to_string(),
        provider: String::new(),
        accepts_images: true,
        secondary: true,
        supports_fast: false,
        free: None,
    })
}

/// The model a session starts on when nobody picked one: the named default
/// where this account lists it, its first row otherwise.
pub async fn default_model() -> ModelId {
    let models = list().await;
    default_model_for(Harness::Antigravity)
        .filter(|id| models.iter().any(|m| &m.id == id))
        .or_else(|| models.first().map(|m| m.id.clone()))
        .unwrap_or_default()
}

/// The id for a `--model` alias: agy's own base id, or one of its per-level
/// slugs (`gemini-4-hydrogen-low`), which names the same model.
pub async fn id_for_arg(alias: &str) -> Option<ModelId> {
    let (base, _) = split_level(alias);
    list().await.into_iter().chain(fallback()).find(|m| m.arg == alias || m.arg == base).map(|m| m.id)
}

/// Drops the cached answer, so the next read asks agy again.
pub fn forget() {
    CACHE.forget();
}

async fn probe() -> Result<Vec<Model>> {
    let bin = crate::binpath::agy().await;
    let mut command = Command::new(&bin);
    command.arg("models").env("PATH", crate::harness::agent_path(&bin)).stdin(Stdio::null()).kill_on_drop(true);
    crate::keyring::keep_quiet(&mut command).await;
    let out = tokio::time::timeout(Duration::from_secs(30), command.output())
        .await
        .context("agy models timed out")?
        .context("couldn't run agy models")?;
    if !out.status.success() {
        bail!("agy models: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let models = parse(&String::from_utf8_lossy(&out.stdout));
    if models.is_empty() {
        bail!("agy models listed nothing this build could read");
    }
    Ok(models)
}

/// The level suffixes agy puts on a slug, longest first so `-xhigh` is not
/// read as `-high`.
const LEVELS: [(&str, Effort); 5] = [
    ("-xhigh", Effort::Xhigh),
    ("-medium", Effort::Medium),
    ("-high", Effort::High),
    ("-low", Effort::Low),
    ("-max", Effort::Max),
];

/// A slug split into its model and level: `gemini-4-hydrogen-low` is
/// `gemini-4-hydrogen` at Low, and `gemini-pro-orchestrator` has no level.
pub fn split_level(slug: &str) -> (&str, Option<Effort>) {
    LEVELS
        .iter()
        .find_map(|(suffix, level)| slug.strip_suffix(suffix).map(|base| (base, Some(*level))))
        .unwrap_or((slug, None))
}

/// Reads `agy models`: a `slug<TAB>Name (Level)` line per row, after a
/// "Fetching available models..." line, folded into one model per base slug in
/// the order agy lists them.
fn parse(out: &str) -> Vec<Model> {
    let mut models: Vec<Model> = Vec::new();
    for line in out.lines() {
        let Some((slug, name)) = line.split_once('\t') else { continue };
        let (slug, name) = (slug.trim(), name.trim());
        if slug.is_empty() || slug.contains(char::is_whitespace) {
            continue;
        }
        let (base, level) = split_level(slug);
        let label = match level {
            Some(_) => name.rsplit_once(" (").map_or(name, |(label, _)| label),
            None => name,
        };
        let at = match models.iter().position(|m| m.arg == base) {
            Some(at) => at,
            None => {
                models.push(row(base, label, Vec::new()));
                models.len() - 1
            }
        };
        if let Some(level) = level {
            let model = &mut models[at];
            if !model.efforts.contains(&level) {
                model.efforts.push(level);
                model.efforts.sort_by_key(|e| rank(*e));
            }
        }
    }
    for model in &mut models {
        model.default_effort = default_level(&model.efforts);
    }
    models
}

/// agy's own starting level where the model has it, else the highest below.
fn default_level(efforts: &[Effort]) -> Option<Effort> {
    efforts
        .iter()
        .rev()
        .find(|e| rank(**e) <= rank(AGY_DEFAULT))
        .or(efforts.first())
        .copied()
}

/// A level's place on the ladder, low to max.
fn rank(level: Effort) -> u8 {
    match level {
        Effort::Low => 0,
        Effort::Medium => 1,
        Effort::High => 2,
        Effort::Xhigh => 3,
        Effort::Max => 4,
        Effort::Ultra => 5,
    }
}

fn row(base: &str, label: &str, efforts: Vec<Effort>) -> Model {
    Model {
        id: ModelId::new(base),
        label: label.to_string(),
        default_effort: default_level(&efforts),
        efforts,
        arg: base.to_string(),
        provider: String::new(),
        // `promptCapabilities.image` is true on the handshake.
        accepts_images: true,
        secondary: false,
        supports_fast: false,
        free: None,
    }
}

/// Gemini 4 Hydrogen is on every plan and the Free default, per Google's
/// models page, so it is what a signed-out machine draws.
fn fallback() -> Vec<Model> {
    vec![row(
        "gemini-4-hydrogen",
        "Gemini 4 Hydrogen",
        vec![Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh],
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `agy models` as 1.5.26 prints it on a personal account, folded into one
    /// model whose ladder is the four levels.
    #[test]
    fn levels_fold_into_one_model() {
        let models = parse(include_str!("fixtures/models.txt"));
        assert_eq!(models.len(), 1);
        let hydrogen = &models[0];
        assert_eq!(hydrogen.arg, "gemini-4-hydrogen");
        assert_eq!(hydrogen.label, "Gemini 4 Hydrogen");
        assert_eq!(hydrogen.efforts, [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh]);
        assert_eq!(hydrogen.default_effort, Some(Effort::High));
    }

    /// Slugs off Google's models page: a model with no level stays whole, and
    /// one stopping at medium starts there.
    #[test]
    fn a_model_without_levels_has_no_ladder() {
        let out = "gemini-pro-orchestrator\tOrchestrator\ngemini-3.8-flash-high\tGemini 3.8 Flash (High)\n\
                   gemini-3.8-flash-medium\tGemini 3.8 Flash (Medium)\n";
        let models = parse(out);
        assert_eq!(models[0].arg, "gemini-pro-orchestrator");
        assert!(models[0].efforts.is_empty());
        assert_eq!(models[1].efforts, [Effort::Medium, Effort::High]);
        assert_eq!(split_level("gemini-4-neon-xhigh"), ("gemini-4-neon", Some(Effort::Xhigh)));
    }

    #[test]
    fn signed_out_lists_nothing() {
        assert!(parse("Fetching available models...\nError: Please sign in to view available models.\n").is_empty());
    }
}

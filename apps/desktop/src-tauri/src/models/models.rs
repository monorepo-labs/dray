//! The model/effort menu the UI renders and the CLI accepts.
//!
//! The top tier goes on the wire as aliases — `claude --model opus` always
//! resolves to the latest Opus, so a dated id there would silently freeze
//! sessions to an old model as new ones ship. A pinned id is a second-tier row,
//! for the reader asking for exactly that.

use crate::harness::claude_code::models as claude_code_models;
use crate::harness::Harness;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
    /// Above [`Effort::Max`], and a real rung rather than a synonym for it —
    /// Codex describes `max` as "maximum reasoning depth for the hardest
    /// problems" and `ultra` as "maximum reasoning **with automatic task
    /// delegation**", and offers both on the same model.
    ///
    /// Offered only where a model reports it: Sol and Terra do, Luna stops at
    /// `max`, and the older generations stop at `xhigh`. Claude Code's list
    /// stops at `max` too — its `ultracode` is a session boolean pairing xhigh
    /// with workflow orchestration, not a level, so it does not belong here
    /// (DRA-140).
    Ultra,
}

impl Effort {
    /// The `--effort` flag value.
    pub fn as_arg(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::Xhigh => "xhigh",
            Effort::Max => "max",
            Effort::Ultra => "ultra",
        }
    }

    /// The inverse, for a value arriving from outside the app — the `dray`
    /// CLI's `--effort`. Strict for [`id_for_arg`]'s reason: a typo is worth
    /// reporting, where silently running a different effort is not.
    pub fn from_arg(alias: &str) -> Option<Self> {
        match alias {
            "low" => Some(Effort::Low),
            "medium" => Some(Effort::Medium),
            "high" => Some(Effort::High),
            "xhigh" => Some(Effort::Xhigh),
            "max" => Some(Effort::Max),
            "ultra" => Some(Effort::Ultra),
            _ => None,
        }
    }
}

/// What an index entry records for a session's model.
///
/// A newtype over the string it has always serialized as. The closed enum this
/// replaces was a validation layer wearing a type's clothes: validity is
/// [`find_model`]'s question, since only the model table knows whether an id
/// names something this build can run — and a harness whose model list is
/// answered at runtime has ids no enum written here could hold.
///
/// An untagged `Known(..) | Named(String)` enum was the first proposal and has
/// a bug in it. Two spellings of one value would exist, identical on the wire
/// and unequal under a derived `PartialEq`, and that equality is what decides
/// whether [`crate::session`] replaces a live child or sends `set_model`. A
/// model reaching one side through the index and the other through the composer
/// would respawn a running session, silently and unreproducibly.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct ModelId(String);

/// The one spelling of "this build cannot name the model".
///
/// `unknown` is what the enum this replaces wrote for an id it did not list, so
/// entries on disk still carry it — and an older build reading a newer index
/// writes it back over every model id it does not know (PI-PLAN.md §4). Both
/// read as this one value, because two spellings of one state is how they drift
/// apart.
const UNSET: &str = "";

/// What pi's `provider/id` spells while no provider is signed in. An older
/// build recorded it as a task's model, and pi refuses to start on it (#2398).
const PI_NO_MODEL: &str = "unknown/unknown";

impl ModelId {
    pub fn new(id: impl Into<String>) -> Self {
        let id = id.into();
        if id == "unknown" || id == PI_NO_MODEL {
            return Self(UNSET.to_string());
        }
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this names no model. [`find_model`] rejects it, and a spawn omits
    /// `--model` — which for a harness that picks its own default is the honest
    /// answer rather than a failure.
    pub fn is_unset(&self) -> bool {
        self.0 == UNSET
    }
}

impl Default for ModelId {
    fn default() -> Self {
        Self(UNSET.to_string())
    }
}

impl std::fmt::Display for ModelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Normalizes on the way in, so the sentinel has one spelling everywhere above
/// this line.
impl<'de> Deserialize<'de> for ModelId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::new(String::deserialize(d)?))
    }
}

/// The model a session starts on when nobody picked one.
///
/// Per-harness because a harness cannot run another's models at all — handing
/// Codex `opus` fails the spawn rather than falling back. Both named ones are
/// the strong model deliberately: this is the default for a session nobody is
/// sitting in front of, where a weak model costs work redone by hand.
///
/// `None` for pi, meaning pass no `--model` and let pi's own settings decide.
/// It is the only honest answer — pi is multi-provider, so any constant named
/// here might not exist on the machine, and a spawn failing with "model not
/// found" for a model the reader never picked is the worst possible first run.
/// It is also the right one: a pi user has already told pi which model they
/// want, and overriding that from a wrapper is presumptuous.
///
/// Stated on the frontend too, in `DEFAULT_MODEL_FOR` in `lib/model.ts`, since
/// neither side can call the other.
pub fn default_model_for(harness: Harness) -> Option<ModelId> {
    match harness {
        Harness::ClaudeCode => Some(ModelId::new("opus")),
        Harness::Codex => Some(ModelId::new("gpt-6.2-sol")),
        // Multi-provider, all three, so any constant here might name a model
        // the reader has no key for. Their own settings already say.
        Harness::Pi | Harness::Omp | Harness::Fx | Harness::OpenCode => None,
        // Single-vendor, unlike the two above, so a constant here names a model
        // every signed-in reader has. The list is still a probe — xAI ships
        // models faster than Dray does — and nothing checks this against it:
        // `grok::models::default_model` would, the guard Codex's default
        // takes, and has no caller.
        Harness::Grok => Some(ModelId::new("grok-4.7")),
        // On every Antigravity plan, Free included, per Google's models page.
        Harness::Antigravity => Some(ModelId::new("gemini-4-hydrogen")),
        // No list to default out of, and nothing will spawn for it anyway, so
        // there is no model to name — the same `None` pi takes, for a different
        // reason.
        Harness::Acp(_) | Harness::Other(_) => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Model {
    /// What an index entry records.
    pub id: ModelId,
    pub label: String,
    /// Empty means the model has no effort levels. The CLI tolerates `--effort`
    /// on such a model and ignores it, so this drives the UI and keeps the
    /// persisted value honest rather than preventing a crash.
    pub efforts: Vec<Effort>,
    pub default_effort: Option<Effort>,
    /// What `--model` receives, where that differs from the persisted id.
    ///
    /// The two genuinely differ — `gpt56_sol` on disk, `gpt-5.6-sol` on the
    /// command line — which is why the enum this replaces needed an `as_arg`
    /// table at all. That table, moved onto the row it describes, so a
    /// discovered model carries its own alias instead of needing an arm here.
    pub arg: String,
    /// Who serves it, where the harness has more than one.
    ///
    /// Empty for the two single-vendor harnesses, which is what the picker
    /// reads as "do not group". pi's ids are `provider/model`, so the split is
    /// its own and made once, in `harness/pi/models.rs`.
    #[serde(default)]
    pub provider: String,
    /// Whether the composer's image tray can send to this model at all.
    ///
    /// A real one says no: `gpt-5.3-codex-spark` reports `input: ["text"]`, and
    /// a tray that offers to attach a screenshot to it fails at the send with a
    /// sentence the reader cannot act on.
    #[serde(default)]
    pub accepts_images: bool,
    /// Left out of the picker's default shortlist, so off until the reader
    /// turns it on under "Shortlist models".
    ///
    /// Shift+Tab cycles the shortlist in order, which only works while it is
    /// short — so this is what keeps a fresh install's short as pinned and
    /// older models are added. The flag decides what is *drawn* by default,
    /// never what may be run. The frontend reads it once, at seeding.
    #[serde(default)]
    pub secondary: bool,
    /// Whether this model has a fast mode to ask for.
    ///
    /// Per *model*, never per family, because both CLIs that have one answer it
    /// that way: Claude Code offers fast mode on Opus alone, and Codex reports
    /// `serviceTiers` row by row. A row wrongly marked here draws a switch that
    /// silently changes nothing — Codex accepts an unknown `serviceTier` with
    /// no error at all — so it follows the wire wherever the wire answers.
    #[serde(default)]
    pub supports_fast: bool,
    /// Whether it costs nothing to run, by its agent's own word: OpenCode runs
    /// such a model with no sign-in. `None` where the agent didn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub free: Option<bool>,
}

impl Model {
    fn new(
        id: &str,
        arg: &str,
        label: &str,
        efforts: Vec<Effort>,
        default_effort: Option<Effort>,
    ) -> Self {
        Self {
            id: ModelId::new(id),
            label: label.into(),
            efforts,
            default_effort,
            arg: arg.into(),
            // One vendor each, so there is nothing for the picker to group by.
            provider: String::new(),
            accepts_images: true,
            secondary: false,
            supports_fast: false,
            free: None,
        }
    }

    /// Leaves the row out of the default shortlist.
    fn under_more(self) -> Self {
        Self {
            secondary: true,
            ..self
        }
    }

    /// Marks the row as having a fast mode.
    fn with_fast(self) -> Self {
        Self {
            supports_fast: true,
            free: None,
            ..self
        }
    }
}

/// Claude Code's model table — the fallback since v2.1.310, whose `initialize`
/// lists the models itself (`harness/claude_code/models.rs`). It is what the
/// picker draws until that answer lands, and what decides a listed row's
/// shortlist tier.
///
/// Two in the default shortlist and the rest off until the reader turns them
/// on, which is what keeps Shift+Tab worth a chord — it cycles the shortlist
/// alone, and two presses covers it. The split is by how often a row is reached for, not by how good
/// the model is: Sonnet and Haiku are picked deliberately when they are picked
/// at all, where the top two are what a session is flipped between mid-thought.
///
/// **`fable` and `claude-fable-5` are both here on purpose, and the pair is
/// the whole reason this list has a second tier.** An alias follows the latest
/// model — `fable` resolves to `claude-fable-5-2` today, and to whatever ships
/// next without anything here changing — which is what the top level wants and
/// what makes a dated id wrong there. But following the latest is exactly what
/// a reader pinning a previous generation is asking *not* to do, so pinned ids
/// sit in the second tier — as every pinned row the CLI lists does.
pub fn claude_models() -> Vec<Model> {
    use Effort::*;

    let all = vec![Low, Medium, High, Xhigh, Max];

    vec![
        Model::new("fable", "fable", "Fable 5.2", all.clone(), Some(High)),
        // Opus alone, and that is the CLI's own rule rather than a choice here:
        // it gates fast mode on the resolved model naming `opus-5`, and reports
        // `fast_mode_state: "off"` beside a reason for anything else. Verified
        // against v2.1.270.
        Model::new("opus", "opus", "Opus 5.5", all.clone(), Some(High)).with_fast(),
        Model::new(
            "claude-fable-5",
            "claude-fable-5",
            "Fable 5",
            all.clone(),
            Some(High),
        )
        .under_more(),
        Model::new(
            "claude-opus-5",
            "claude-opus-5",
            "Opus 5",
            all.clone(),
            Some(High),
        )
        .with_fast()
        .under_more(),
        // The model a refusal falls back to (`model_refusal_fallback` names
        // `claude-opus-4-8`), listed so the session can record where it went.
        // No fast mode: retired there (`claude_code::models::fast_retired`).
        Model::new(
            "claude-opus-4-8",
            "claude-opus-4-8",
            "Opus 4.8",
            all.clone(),
            Some(High),
        )
        .under_more(),
        Model::new("sonnet", "sonnet", "Sonnet 5.5", all.clone(), Some(High)).under_more(),
        // Haiku 5.5 takes the whole ladder (v2.1.310's `initialize`), where
        // Haiku 4.5 took none.
        Model::new("haiku", "haiku", "Haiku 5.5", all, Some(High)).under_more(),
    ]
}

/// Codex's model table — the fallback since `harness/codex/models.rs` asks
/// `model/list` itself. It is what the picker draws where that probe cannot
/// run, and what orders the rows it does answer.
///
/// `ultra` is offered per model rather than across the family, because Codex
/// answers it that way: Sol and Terra report it, Luna does not.
pub fn codex_models() -> Vec<Model> {
    use Effort::*;

    // The two current families only. Older generations keep their ids, aliases and
    // context windows — a session started on one resumes and reads back — they
    // are simply not offered, since a picker is a recommendation and nothing
    // here recommends last year's model.
    //
    // **Medium by default, where Claude's models default to High.** Codex
    // reasons at every level and starts here itself; `resolve_effort` reads
    // this, so the flag follows without a second constant.
    let all = vec![Low, Medium, High, Xhigh, Max];
    let with_ultra = vec![Low, Medium, High, Xhigh, Max, Ultra];

    // Fast on every row, which is what `model/list` answers — each one carries
    // `serviceTiers: [{id: "priority", name: "Fast", …}]`, Luna and the hidden
    // rows included. This table is only what a missing or broken `codex` leaves
    // the picker drawing; a real read overwrites it row by row.
    //
    // **Labels carry the generation** now that two Sols sit side by side. The
    // GPT-6 rows are keyed by their wire id rather than an `gpt6_*` spelling:
    // a Codex that listed them before this build named them was already minted
    // under the wire id, so sessions on disk hold `gpt-6-sol` and must keep
    // finding their row. 6.1 Sol and every newer row are keyed the same way
    // for the same reason, and the top level stays the three ⇧⇥ cycles:
    // Codex 0.171's default and its sibling, then last generation's Sol.
    vec![
        Model::new(
            "gpt-6.2-sol",
            "gpt-6.2-sol",
            "6.2 Sol",
            with_ultra.clone(),
            Some(Medium),
        )
        .with_fast(),
        Model::new(
            "gpt-6.2-astra",
            "gpt-6.2-astra",
            "6.2 Astra",
            with_ultra.clone(),
            Some(Medium),
        )
        .with_fast(),
        Model::new(
            "gpt-6.1-sol",
            "gpt-6.1-sol",
            "6.1 Sol",
            with_ultra.clone(),
            Some(Medium),
        )
        .with_fast(),
        Model::new(
            "gpt-6.1-terra",
            "gpt-6.1-terra",
            "6.1 Terra",
            with_ultra.clone(),
            Some(Medium),
        )
        .with_fast()
        .under_more(),
        Model::new(
            "gpt6_astra",
            "gpt-6-astra",
            "6 Astra",
            with_ultra.clone(),
            Some(Medium),
        )
        .with_fast()
        .under_more(),
        Model::new(
            "gpt-6-sol",
            "gpt-6-sol",
            "6 Sol",
            with_ultra.clone(),
            Some(Medium),
        )
        .with_fast()
        .under_more(),
        Model::new(
            "gpt56_sol",
            "gpt-5.6-sol",
            "5.6 Sol",
            with_ultra.clone(),
            Some(Medium),
        )
        .with_fast()
        .under_more(),
        Model::new(
            "gpt-6-luna",
            "gpt-6-luna",
            "6 Luna",
            all.clone(),
            Some(Medium),
        )
        .with_fast()
        .under_more(),
        Model::new(
            "gpt56_terra",
            "gpt-5.6-terra",
            "5.6 Terra",
            with_ultra,
            Some(Medium),
        )
        .with_fast()
        .under_more(),
        Model::new("gpt56_luna", "gpt-5.6-luna", "5.6 Luna", all, Some(Medium))
            .with_fast()
            .under_more(),
    ]
}

/// Every Codex model this build can still *run*, listed or not.
///
/// [`codex_models`] is the picker's list and stops at the current family; this
/// is what [`find_model`] searches, so a session started on an older one
/// resumes instead of failing at the spawn with "unknown model".
pub(crate) fn every_codex_model() -> Vec<Model> {
    use Effort::*;

    let older = vec![Low, Medium, High, Xhigh];

    let mut all = codex_models();
    all.extend([
        Model::new("gpt55", "gpt-5.5", "GPT-5.5", older.clone(), Some(Medium)),
        Model::new("gpt54", "gpt-5.4", "GPT-5.4", older.clone(), Some(Medium)),
        Model::new(
            "gpt54_mini",
            "gpt-5.4-mini",
            "GPT-5.4-Mini",
            older,
            Some(Medium),
        ),
    ]);
    all
}

/// The static table for a harness, where this build holds one.
///
/// Empty for pi, fx and grok: each one's list is answered by the machine, so it
/// arrives from a probe rather than from here. The picker reads `list_models`,
/// which asks the CLI first.
pub fn models_for(harness: Harness) -> Vec<Model> {
    match harness {
        Harness::ClaudeCode => claude_models(),
        Harness::Codex => codex_models(),
        Harness::Pi | Harness::Omp | Harness::Fx | Harness::Grok | Harness::OpenCode | Harness::Antigravity => Vec::new(),
        // Empty rather than a guess: this build cannot say what that harness
        // runs, and offering Claude's list would let a picker set a model the
        // session's own agent has never heard of.
        Harness::Acp(_) | Harness::Other(_) => Vec::new(),
    }
}

/// Whether a harness can *run* a model, which is a wider question than whether
/// it offers one.
///
/// The two differ by exactly the models retired from a picker, and reading the
/// offered list for this is the bug it exists to prevent: a session started on
/// an older model would stop resuming the day its successor shipped, refused
/// for a stance nobody changed.
///
/// pi answers by elimination — anything that is not another harness's alias —
/// because only pi knows its own list and it changes with the reader's logins.
/// That is enough for the job: this exists to stop a Claude alias reaching a pi
/// spawn, and pi's own `Model not found` names anything narrower.
pub fn runs_on(id: &ModelId, harness: Harness) -> bool {
    if id.is_unset() {
        return false;
    }

    match harness {
        Harness::ClaudeCode => claude_code_models::find(id).is_some(),
        Harness::Codex => every_codex_model().iter().any(|m| &m.id == id),
        Harness::Pi | Harness::Omp | Harness::Grok | Harness::OpenCode | Harness::Antigravity | Harness::Acp(_) => {
            find_model(id).is_none()
        }
        // fx's codex provider names its models by Codex's wire ids, and the
        // GPT-6 rows above are keyed by theirs. A row whose id *is* its wire id
        // is therefore no other harness's alias, and reading it as one refused
        // fx `gpt-6-sol` as "not a fx model".
        Harness::Fx => {
            claude_code_models::find(id).is_none()
                && every_codex_model()
                    .iter()
                    .all(|m| &m.id != id || m.arg == id.as_str())
        }
        // Nothing runs on a harness this build cannot spawn, and `false` is
        // the safe direction: it refuses a model rather than recording one
        // against a session that could never use it.
        Harness::Other(_) => false,
    }
}

/// `None` for anything this build doesn't list, including the unset sentinel
/// read back from an older index entry — so a spawn omits `--model` or fails
/// loudly rather than silently running a different model.
///
/// Searches both static harnesses because a model id names exactly one of them:
/// their aliases do not overlap, so there is nothing for a harness argument to
/// disambiguate and asking for one would only let a caller pass the wrong one.
/// pi's models are not here at all, which is what [`runs_on`] reads.
pub fn find_model(id: &ModelId) -> Option<Model> {
    if id.is_unset() {
        return None;
    }

    claude_code_models::find(id).or_else(|| every_codex_model().into_iter().find(|m| &m.id == id))
}

/// The id for a `--model` alias arriving from outside the app — the `dray`
/// CLI's own flag — or `None` where this harness cannot run it.
///
/// Deliberately strict for the two harnesses with a table: an unrecognized
/// alias is a typo worth reporting, where silently running a different model is
/// not. pi has no table to be strict against, so any alias is taken as written
/// and pi's own `Model not found: nope/nope` is the sentence that reports it —
/// which names exactly what was wrong, where a guess here could not.
pub fn id_for_arg(alias: &str, harness: Harness) -> Option<ModelId> {
    if alias.is_empty() {
        return None;
    }

    let id = match harness {
        Harness::Pi | Harness::Omp | Harness::Fx | Harness::Grok | Harness::OpenCode | Harness::Acp(_) => ModelId::new(alias),
        // A per-level slug (`gemini-4-hydrogen-low`) names the model alone.
        Harness::Antigravity => ModelId::new(crate::harness::antigravity::models::split_level(alias).0),
        _ => claude_code_models::known()
            .into_iter()
            .chain(every_codex_model())
            .find(|m| m.arg == alias)
            .map(|m| m.id)
            // A pinned Claude id nothing has listed yet, taken as written.
            .or_else(|| claude_code_models::find(&ModelId::new(alias)).map(|m| m.id))?,
    };

    // One gate for all three, so an alias can never resolve to a model its own
    // harness cannot run. It is the pi arm this catches: taking any alias as
    // written also takes `opus`, and a session recorded on it would fail at the
    // spawn for a model nobody typed — an inherited one, from a parent on
    // another harness.
    runs_on(&id, harness).then_some(id)
}

/// The effort actually sent for `(model, requested)`. `None` means omit the
/// flag — either the model takes none, or the request isn't one it supports.
pub fn resolve_effort(model: &Model, requested: Option<Effort>) -> Option<Effort> {
    if model.efforts.is_empty() {
        return None;
    }

    match requested {
        Some(e) if model.efforts.contains(&e) => Some(e),
        _ => model.default_effort,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> ModelId {
        ModelId::new(s)
    }

    /// A model dropped from the picker must still resume. The two lists differ
    /// by exactly the retired models, and reading the offered one for "may this
    /// run" is what would strand every session on an older generation.
    #[test]
    fn a_retired_model_still_runs_but_is_not_offered() {
        assert!(runs_on(&id("gpt55"), Harness::Codex));
        assert!(find_model(&id("gpt55")).is_some());
        assert!(!models_for(Harness::Codex)
            .iter()
            .any(|m| m.id == id("gpt55")));
    }

    /// Every model the picker offers reasons — so a harness switch can never
    /// land the composer on a model with no effort.
    #[test]
    fn the_offered_codex_models_are_the_current_family() {
        let offered = models_for(Harness::Codex);

        assert_eq!(
            offered.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(),
            [
                "6.2 Sol", "6.2 Astra", "6.1 Sol", "6.1 Terra", "6 Astra", "6 Sol", "5.6 Sol",
                "6 Luna", "5.6 Terra", "5.6 Luna"
            ]
        );
        // Medium, where Claude's default is High. Cheap to state, and the one
        // number a reader would otherwise have to open the picker to learn.
        assert!(offered
            .iter()
            .all(|m| m.default_effort == Some(Effort::Medium)));

        // Shift+Tab cycles the top level, so three is the budget here as well.
        let cycled: Vec<&str> = offered
            .iter()
            .filter(|m| !m.secondary)
            .map(|m| m.label.as_str())
            .collect();
        assert_eq!(cycled, ["6.2 Sol", "6.2 Astra", "6.1 Sol"]);
    }

    /// `ultra` is per model, not per family — Codex reports it on Sol and Terra
    /// and stops Luna at `max`. Offering it across the three would put a level
    /// on the wire that the model refuses.
    ///
    /// It is also **not** a synonym for `max`: Codex describes `max` as maximum
    /// reasoning depth and `ultra` as maximum reasoning *with automatic task
    /// delegation*, and lists both on the same model.
    #[test]
    fn only_the_codex_models_that_report_ultra_offer_it() {
        let tops: Vec<(String, Option<Effort>)> = codex_models()
            .into_iter()
            .map(|m| (m.label, m.efforts.last().copied()))
            .collect();

        assert_eq!(
            tops,
            [
                ("6.2 Sol".to_string(), Some(Effort::Ultra)),
                ("6.2 Astra".to_string(), Some(Effort::Ultra)),
                ("6.1 Sol".to_string(), Some(Effort::Ultra)),
                ("6.1 Terra".to_string(), Some(Effort::Ultra)),
                ("6 Astra".to_string(), Some(Effort::Ultra)),
                ("6 Sol".to_string(), Some(Effort::Ultra)),
                ("5.6 Sol".to_string(), Some(Effort::Ultra)),
                ("6 Luna".to_string(), Some(Effort::Max)),
                ("5.6 Terra".to_string(), Some(Effort::Ultra)),
                ("5.6 Luna".to_string(), Some(Effort::Max)),
            ]
        );

        // Claude's list stops at max: its `ultracode` is a session boolean
        // pairing xhigh with workflow orchestration, not a rung (DRA-140).
        assert!(claude_models()
            .iter()
            .all(|m| !m.efforts.contains(&Effort::Ultra)));
    }

    /// `haiku` resolves to Haiku 5.5, which takes every level (v2.1.310). The
    /// table once said Haiku 4.5 with none, so `--effort` was never passed.
    #[test]
    fn haiku_takes_the_whole_ladder() {
        let haiku = find_model(&id("haiku")).unwrap();

        assert_eq!(haiku.label, "Haiku 5.5");
        assert_eq!(resolve_effort(&haiku, Some(Effort::Max)), Some(Effort::Max));
        assert_eq!(resolve_effort(&haiku, None), Some(Effort::High));
    }

    #[test]
    fn unsupported_effort_falls_back_to_the_model_default() {
        let opus = find_model(&id("opus")).unwrap();

        assert_eq!(resolve_effort(&opus, Some(Effort::Low)), Some(Effort::Low));
        assert_eq!(resolve_effort(&opus, None), Some(Effort::High));
    }

    /// The `arg` is what `--model` receives, and a **top-level** one must stay
    /// a bare alias — a dated name there would freeze the picker's everyday
    /// models to a generation that stops receiving updates.
    ///
    /// The rule binds one direction only: "More models" holds both shapes, an
    /// alias for a model that is merely reached for less often (`haiku`) and a
    /// pinned id for a generation the reader is asking not to be moved off
    /// (`claude-fable-5`). Only the top level is alias-or-nothing.
    #[test]
    fn only_the_top_level_claude_models_are_bare_aliases() {
        for model in claude_models().iter().filter(|m| !m.secondary) {
            assert!(
                !model.arg.contains('-'),
                "{} is a dated id at the top level; that tier wants an alias",
                model.arg
            );
        }

        assert!(
            claude_models()
                .iter()
                .any(|m| m.secondary && m.arg.contains('-')),
            "nothing is pinned, so this test is asserting against an empty tier"
        );
    }

    /// Shift+Tab cycles the top level in order, so its length is what decides
    /// whether the chord beats opening the menu at all. Two is the budget.
    #[test]
    fn the_claude_shortcut_cycles_two_models() {
        let cycled: Vec<String> = claude_models()
            .into_iter()
            .filter(|m| !m.secondary)
            .map(|m| m.label)
            .collect();

        assert_eq!(cycled, ["Fable 5.2", "Opus 5.5"]);
    }

    /// The submenu is drawn in list order, so the order is the list's.
    #[test]
    fn more_models_runs_newest_family_first() {
        let more: Vec<String> = claude_models()
            .into_iter()
            .filter(|m| m.secondary)
            .map(|m| m.label)
            .collect();

        assert_eq!(more, ["Fable 5", "Opus 5", "Opus 4.8", "Sonnet 5.5", "Haiku 5.5"]);
    }

    /// The flag decides where a row is drawn and nothing else. A model reached
    /// through the submenu has to spawn exactly like one reached at the top
    /// level, or "More models" is a menu of models that cannot be run.
    #[test]
    fn a_model_under_more_still_runs() {
        let more: Vec<Model> = claude_models().into_iter().filter(|m| m.secondary).collect();
        assert!(!more.is_empty());

        for model in more {
            assert!(runs_on(&model.id, Harness::ClaudeCode));
            assert!(find_model(&model.id).is_some());
            assert_eq!(
                id_for_arg(&model.arg, Harness::ClaudeCode),
                Some(model.id.clone())
            );
        }
    }

    /// The persisted id and the CLI alias genuinely differ, and this is the
    /// pair that proves the split earns its place. Reading one for the other
    /// spawns with `gpt56_sol`, which Codex does not know.
    #[test]
    fn the_persisted_id_is_not_the_cli_alias() {
        let sol = find_model(&id("gpt56_sol")).unwrap();

        assert_eq!(sol.id.as_str(), "gpt56_sol");
        assert_eq!(sol.arg, "gpt-5.6-sol");
    }

    /// Every id the old enum could write must still name its model, or a real
    /// index entry loses the model it was started on.
    ///
    /// The spellings are `serde(rename_all = "snake_case")` applied to the
    /// variants this replaced, which is what 240 entries on disk carry.
    #[test]
    fn every_shipped_id_still_resolves() {
        for spelling in [
            "opus",
            "sonnet",
            "fable",
            "haiku",
            "gpt6_astra",
            "gpt-6.2-sol",
            "gpt-6.2-astra",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-6-sol",
            "gpt-6-luna",
            "gpt56_sol",
            "gpt56_terra",
            "gpt56_luna",
            "gpt55",
            "gpt54",
            "gpt54_mini",
        ] {
            let parsed: ModelId = serde_json::from_str(&format!("\"{spelling}\"")).unwrap();

            assert_eq!(parsed.as_str(), spelling);
            assert!(
                find_model(&parsed).is_some(),
                "{spelling} no longer names a model"
            );
            assert_eq!(
                serde_json::to_string(&parsed).unwrap(),
                format!("\"{spelling}\""),
                "{spelling} does not round-trip byte-identically"
            );
        }
    }

    /// Both spellings of "this build cannot name the model" have to read as one
    /// value, or the sentinel drifts into two states that compare unequal —
    /// and that comparison is what decides whether a live child is replaced.
    #[test]
    fn unknown_and_empty_are_one_sentinel() {
        let from_old_enum: ModelId = serde_json::from_str("\"unknown\"").unwrap();
        let from_a_fresh_entry: ModelId = serde_json::from_str("\"\"").unwrap();
        let from_a_signed_out_pi: ModelId = serde_json::from_str("\"unknown/unknown\"").unwrap();

        assert_eq!(from_old_enum, from_a_fresh_entry);
        assert_eq!(from_a_signed_out_pi, from_a_fresh_entry);
        assert_eq!(from_old_enum, ModelId::default());
        assert!(from_old_enum.is_unset());
        assert!(find_model(&from_old_enum).is_none());
        assert!(!runs_on(&from_old_enum, Harness::Pi));
    }

    /// fx's codex provider and Codex's own table share wire ids, and fx has to
    /// keep running its own. A Dray alias for another harness is still refused.
    #[test]
    fn fx_runs_a_wire_id_the_codex_table_also_holds() {
        for wire in ["gpt-6-sol", "gpt-6-luna", "gpt-6.1-sol"] {
            assert!(find_model(&id(wire)).is_some(), "{wire} left the Codex table");
            assert!(runs_on(&id(wire), Harness::Fx), "fx refused {wire}");
            assert_eq!(id_for_arg(wire, Harness::Fx), Some(id(wire)));
        }
        assert!(!runs_on(&id("gpt6_astra"), Harness::Fx));
        assert!(!runs_on(&id("opus"), Harness::Fx));
        assert!(!runs_on(&id("gpt-6-sol"), Harness::Pi));
    }

    /// An index entry naming a model this build dropped must not fail the whole
    /// index read, and must not reach a spawn either. It keeps its own spelling
    /// rather than being folded into the sentinel — the id is what the session
    /// was started on, and a later build that lists it again should find it.
    #[test]
    fn a_retired_model_reads_back_and_is_rejected() {
        let dated: ModelId = serde_json::from_str("\"opus-4-1-20250805\"").unwrap();

        assert_eq!(dated.as_str(), "opus-4-1-20250805");
        assert!(find_model(&dated).is_none());
    }

    /// A typo is worth reporting for the two harnesses that have a table, and
    /// cannot be reported for the one that does not.
    #[test]
    fn an_alias_resolves_only_where_its_harness_can_run_it() {
        assert_eq!(
            id_for_arg("opus", Harness::ClaudeCode),
            Some(id("opus")),
            "an alias must resolve to its persisted id, not to itself"
        );
        assert_eq!(id_for_arg("gpt-5.6-sol", Harness::Codex), Some(id("gpt56_sol")));

        assert_eq!(id_for_arg("opus", Harness::Codex), None);
        assert_eq!(id_for_arg("gpt-5.6-sol", Harness::ClaudeCode), None);
        assert_eq!(id_for_arg("nope", Harness::ClaudeCode), None);

        // pi takes any alias it is given, since only pi knows its own list.
        assert_eq!(
            id_for_arg("anthropic/claude-sonnet-4-5", Harness::Pi),
            Some(id("anthropic/claude-sonnet-4-5"))
        );
        // Except another harness's, which is the one thing it can rule out.
        assert_eq!(id_for_arg("opus", Harness::Pi), None);
        assert_eq!(id_for_arg("", Harness::Pi), None);
    }

    /// The multi-provider pair name no default, and the rest must not lose
    /// theirs to the `Option` that makes room for it.
    #[test]
    fn only_the_multi_provider_harnesses_have_no_default_model() {
        assert_eq!(default_model_for(Harness::ClaudeCode), Some(id("opus")));
        assert_eq!(default_model_for(Harness::Codex), Some(id("gpt-6.2-sol")));
        assert_eq!(default_model_for(Harness::Grok), Some(id("grok-4.7")));
        assert_eq!(default_model_for(Harness::Pi), None);
        assert_eq!(default_model_for(Harness::Fx), None);

        // grok's default is in no table `find_model` holds — its list is a
        // probe — so it is checked on the one thing that still has to hold,
        // which is that grok can run it.
        let grok = default_model_for(Harness::Grok).unwrap();
        assert!(runs_on(&grok, Harness::Grok));

        for harness in [Harness::ClaudeCode, Harness::Codex] {
            let default = default_model_for(harness).unwrap();
            assert!(
                runs_on(&default, harness),
                "{harness:?} defaults to a model it cannot run"
            );
            assert!(find_model(&default).is_some());
        }
    }
}

#[cfg(test)]
mod wire_tests {
    use super::*;

    /// The frontend sends `effort: null` for a model with no levels; Tauri
    /// deserializes command args from JSON, so this is the real shape.
    #[test]
    fn effort_round_trips_through_null() {
        let none: Option<Effort> = serde_json::from_str("null").unwrap();
        assert_eq!(none, None);

        let some: Option<Effort> = serde_json::from_str("\"xhigh\"").unwrap();
        assert_eq!(some, Some(Effort::Xhigh));

        assert_eq!(serde_json::to_string(&Some(Effort::Max)).unwrap(), "\"max\"");
    }

    /// Every level the CLI documents must survive the round trip, or a session
    /// persisted with it fails to load.
    #[test]
    fn every_effort_matches_its_cli_arg() {
        for e in [
            Effort::Low,
            Effort::Medium,
            Effort::High,
            Effort::Xhigh,
            Effort::Max,
            Effort::Ultra,
        ] {
            let json = serde_json::to_string(&e).unwrap();
            assert_eq!(json, format!("\"{}\"", e.as_arg()));
            assert_eq!(Effort::from_arg(e.as_arg()), Some(e), "{} lost its inverse", e.as_arg());
        }
    }

    /// The id is a bare string on the wire, not a wrapper object — which is
    /// what every entry on disk already holds, and what makes this change a
    /// rename rather than a migration.
    #[test]
    fn a_model_id_is_a_bare_string() {
        assert_eq!(
            serde_json::to_string(&ModelId::new("opus")).unwrap(),
            "\"opus\""
        );
    }

    /// Opus alone, which is the CLI's own gate rather than a taste — it refuses
    /// fast mode to anything whose resolved model does not name `opus-5`, and
    /// Opus 4.8's is retired. Pinned because `send_msg` clamps the pick against this: a row
    /// wrongly marked here would persist `fast: true` on a session running at
    /// ordinary speed, and `dray new` hands that down to every child.
    #[test]
    fn claude_offers_fast_mode_on_opus_alone() {
        let offered: Vec<(String, bool)> = claude_models()
            .into_iter()
            .map(|m| (m.id.to_string(), m.supports_fast))
            .collect();

        assert_eq!(
            offered,
            [
                ("fable".to_string(), false),
                ("opus".to_string(), true),
                ("claude-fable-5".to_string(), false),
                ("claude-opus-5".to_string(), true),
                ("claude-opus-4-8".to_string(), false),
                ("sonnet".to_string(), false),
                ("haiku".to_string(), false),
            ]
        );
    }
}

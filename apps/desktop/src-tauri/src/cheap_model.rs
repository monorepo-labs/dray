//! The model background jobs run on for pi and OpenCode, whose providers are
//! the reader's own.
//!
//! Claude Code, Codex and fx each have one cheap model to name, written into
//! [`crate::title::cheap_command`]. pi and OpenCode serve whatever providers
//! the reader signed into, so the pick is made here, in three steps:
//!
//! 1. **OpenCode's own `small_model`**, where the reader set one: it is their
//!    answer to exactly this question.
//! 2. **A measured pick for the popular providers** ([`known`]): the Codex
//!    subscription, OpenCode Zen and Go, and the Vercel AI Gateway.
//! 3. **The cheapest fitting model on models.dev** for any other provider
//!    signed in: the catalogue OpenCode itself reads, cached under `~/.dray`.
//!
//! `None` from all three leaves the spawn naming no model, so the harness runs
//! the reader's own default — dearer, but it is a model they can run.
//!
//! Which providers are signed in comes off each harness's own credential store
//! ([`crate::accounts::signed_in_providers`]), its config, and the environment
//! keys the popular providers read.

use crate::harness::Harness;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A model to name on the spawn: the harness's own provider id, and the
/// model's id within that provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pick {
    pub provider: String,
    pub model: String,
}

impl Pick {
    fn new(provider: &str, model: &str) -> Self {
        Pick { provider: provider.to_string(), model: model.to_string() }
    }

    /// `provider/model`, OpenCode's spelling of one model.
    pub fn joined(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }
}

/// A pick is read per job and stands this long, so a provider signed in while
/// Dray is open is used within minutes, and the v2 sign-in read (a spawn) is
/// not paid per message.
const PICK_FRESH_FOR: Duration = Duration::from_secs(120);

static PICKS: LazyLock<crate::harness::ProbeCache<Option<Pick>>> =
    LazyLock::new(|| crate::harness::ProbeCache::new(PICK_FRESH_FOR));

/// The cheap model for `harness`'s background jobs, or `None` to run its
/// default. Only pi and OpenCode have anything to pick.
pub(crate) async fn pick(harness: Harness) -> Option<Pick> {
    if !matches!(harness, Harness::Pi | Harness::OpenCode) {
        return None;
    }
    let picked = PICKS
        .get_or_probe(harness.label(), || async {
            let reader = match harness {
                Harness::Pi => pi_reader().await,
                _ => opencode_reader().await,
            };
            let catalogue = catalogue().await;
            let served = (harness == Harness::Pi).then(pi_served).flatten();
            let picked = choose(harness, &reader, catalogue.as_deref(), served.as_ref());
            eprintln!(
                "[cheap model] {}: {} (signed in: {})",
                harness.label(),
                picked.as_ref().map_or("the reader's default".to_string(), Pick::joined),
                reader.providers.join(", ")
            );
            Ok(picked)
        })
        .await;
    picked.ok().flatten()
}

/// What a harness's config and stores say about the reader.
#[derive(Debug, Default)]
struct Reader {
    /// The provider their default model is on, tried first.
    default_provider: Option<String>,
    /// OpenCode's `small_model`, `provider/model` as written.
    small_model: Option<String>,
    /// Every provider holding a credential, by the harness's own id.
    providers: Vec<String>,
}

/// The measured pick for a provider this build knows, by the harness's own
/// provider id.
///
/// **`gpt-6-luna` everywhere**, because each of these serves it and it was the
/// cheapest that wrote a clean answer: on the gateway through pi, ~1.1s and
/// ~125 tokens a title at $0.10/$0.50 per million, against Claude Haiku 5.5's
/// ~1.1s at about twenty times the cost as pi priced it; through OpenCode,
/// ~2.1s and 155 tokens. Zero-priced models are left out on purpose — every
/// free Zen model timed out from the test box, and free tiers are promotions
/// that come and go.
fn known(harness: Harness, provider: &str) -> Option<&'static str> {
    match (harness, provider) {
        // pi's Codex subscription, and OpenCode's `openai`, which holds the
        // same subscription's OAuth or an API key; both serve the id bare.
        (Harness::Pi, "openai-codex") | (Harness::OpenCode, "openai") => Some("gpt-6-luna"),
        (Harness::Pi | Harness::OpenCode, "opencode" | "opencode-go") => Some("gpt-6-luna"),
        (Harness::Pi, "vercel-ai-gateway") | (Harness::OpenCode, "vercel") => Some("openai/gpt-6-luna"),
        _ => None,
    }
}

/// The popular providers in the order they are tried after the reader's
/// default: subscriptions first, since a job there costs nothing extra, then
/// the metered ones.
fn preference(harness: Harness) -> &'static [&'static str] {
    match harness {
        Harness::Pi => &["openai-codex", "opencode-go", "opencode", "vercel-ai-gateway"],
        _ => &["openai", "opencode-go", "opencode", "vercel"],
    }
}

/// The environment keys the popular providers read, so a key exported rather
/// than saved still counts. Only these: scanning every models.dev `env` would
/// read a `GITHUB_TOKEN` as a Copilot sign-in.
fn env_providers(harness: Harness) -> &'static [(&'static str, &'static str)] {
    match harness {
        Harness::Pi => &[("AI_GATEWAY_API_KEY", "vercel-ai-gateway"), ("OPENCODE_API_KEY", "opencode")],
        _ => &[("AI_GATEWAY_API_KEY", "vercel"), ("OPENCODE_API_KEY", "opencode"), ("OPENAI_API_KEY", "openai")],
    }
}

/// models.dev's id for a harness's provider. pi names a few differently.
fn catalogue_id(harness: Harness, provider: &str) -> &str {
    match (harness, provider) {
        (Harness::Pi, "vercel-ai-gateway") => "vercel",
        (Harness::Pi, "openai-codex") => "openai",
        _ => provider,
    }
}

/// The pick, out of what was read. Pure, so the whole decision is testable.
///
/// `served` is pi's own model list by provider, where one is cached: a pick it
/// does not list is passed over, since pi sends an unknown id to the provider
/// as written and the job fails there.
fn choose(
    harness: Harness,
    reader: &Reader,
    catalogue: Option<&Catalogue>,
    served: Option<&HashMap<String, Vec<String>>>,
) -> Option<Pick> {
    if let Some((provider, model)) = reader.small_model.as_deref().and_then(|m| m.split_once('/')) {
        return Some(Pick::new(provider, model));
    }

    let serves = |provider: &str, model: &str| {
        served.and_then(|s| s.get(provider)).is_none_or(|ids| ids.iter().any(|id| id == model))
    };

    let signed_in = |p: &str| reader.providers.iter().any(|q| q == p);
    let mut rest: Vec<&str> = reader.providers.iter().map(String::as_str).collect();
    rest.sort_unstable();
    let mut order: Vec<&str> = Vec::new();
    for provider in reader.default_provider.as_deref().into_iter().chain(preference(harness).iter().copied()).chain(rest) {
        if signed_in(provider) && !order.contains(&provider) {
            order.push(provider);
        }
    }

    for provider in order {
        if let Some(model) = known(harness, provider).filter(|m| serves(provider, m)) {
            return Some(Pick::new(provider, model));
        }
        let rows = catalogue.and_then(|c| c.providers.get(catalogue_id(harness, provider)));
        if let Some(row) = rows.and_then(|rows| cheapest(rows, |id| serves(provider, id))) {
            return Some(Pick::new(provider, &row.id));
        }
    }
    None
}

/// Enough for every prompt these jobs send, a transcript tail included, with
/// room to spare.
const MIN_CONTEXT: u64 = 32_000;

/// The cheapest paid model that calls tools and holds [`MIN_CONTEXT`], newest
/// first on a tie. Tool use stands in for "capable": models.dev marks it, and
/// a model without it is usually an embedding, a classifier or a tiny one.
/// Priced as three input tokens to one output, the shape of these jobs.
fn cheapest(rows: &[Row], serves: impl Fn(&str) -> bool) -> Option<&Row> {
    rows.iter()
        .filter(|r| r.context >= MIN_CONTEXT && r.input + r.output > 0.0 && serves(&r.id))
        .min_by(|a, b| {
            let cost = |r: &Row| 3.0 * r.input + r.output;
            cost(a).total_cmp(&cost(b)).then_with(|| b.released.cmp(&a.released))
        })
}

// pi

/// pi's agent dir: `PI_CODING_AGENT_DIR`, or `~/.pi/agent`.
fn pi_dir() -> Option<std::path::PathBuf> {
    match std::env::var_os("PI_CODING_AGENT_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => Some(dir.into()),
        None => Some(std::env::home_dir()?.join(".pi/agent")),
    }
}

async fn pi_reader() -> Reader {
    let settings = match pi_dir() {
        Some(dir) => read_json(&dir.join("settings.json")).await,
        None => Value::Null,
    };
    let mut providers = crate::accounts::signed_in_providers(Harness::Pi).await;
    add_env_providers(Harness::Pi, &mut providers);
    Reader {
        default_provider: settings.get("defaultProvider").and_then(Value::as_str).map(str::to_string),
        small_model: None,
        providers,
    }
}

/// pi's cached model list as provider → ids, or `None` where nothing is cached.
fn pi_served() -> Option<HashMap<String, Vec<String>>> {
    let models = crate::harness::pi::models::cached()?;
    let mut served: HashMap<String, Vec<String>> = HashMap::new();
    for model in models {
        served.entry(model.provider).or_default().push(model.arg);
    }
    Some(served)
}

// OpenCode

/// OpenCode's global config files, lowest precedence first: `config.json`,
/// `opencode.json`, `opencode.jsonc`, then `OPENCODE_CONFIG`. Project config is
/// not read, and the child does not read it either: every job runs in
/// [`crate::title::scratch_dir`].
fn opencode_configs() -> Vec<std::path::PathBuf> {
    let dir = match std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()) {
        Some(dir) => Some(std::path::PathBuf::from(dir)),
        None => std::env::home_dir().map(|h| h.join(".config")),
    };
    let mut paths: Vec<_> = dir
        .map(|d| ["config.json", "opencode.json", "opencode.jsonc"].map(|f| d.join("opencode").join(f)).to_vec())
        .unwrap_or_default();
    if let Some(path) = std::env::var_os("OPENCODE_CONFIG").filter(|p| !p.is_empty()) {
        paths.push(path.into());
    }
    paths
}

/// The reader's global OpenCode config, layers merged at the top level.
pub(crate) async fn opencode_config() -> serde_json::Map<String, Value> {
    let mut config = serde_json::Map::new();
    for path in opencode_configs() {
        if let Value::Object(layer) = read_json(&path).await {
            config.extend(layer);
        }
    }
    config
}

/// The agent every OpenCode background job runs as: `system` for its whole
/// prompt, no tools.
pub(crate) const OPENCODE_AGENT: &str = "dray-background";

/// `OPENCODE_CONFIG_CONTENT` for a background job: [`OPENCODE_AGENT`], and
/// every MCP server the reader configured turned off.
///
/// **The agent's `prompt` replaces OpenCode's own**, which with its tools is
/// thousands of tokens; measured at 144 input tokens a title with this. The
/// servers are off because OpenCode starts each one before the first turn
/// whether or not a tool can be called, and one can take seconds. The content
/// is merged over the reader's config, so `enabled: false` is all a server
/// needs.
pub(crate) async fn opencode_overrides(system: &str) -> Value {
    let config = opencode_config().await;
    let servers: serde_json::Map<String, Value> = config
        .get("mcp")
        .and_then(Value::as_object)
        .map(|mcp| mcp.keys().map(|name| (name.clone(), serde_json::json!({"enabled": false}))).collect())
        .unwrap_or_default();
    serde_json::json!({
        "agent": {OPENCODE_AGENT: {"mode": "primary", "prompt": system, "tools": {"*": false}}},
        "mcp": servers,
    })
}

async fn opencode_reader() -> Reader {
    let config = opencode_config().await;
    let mut providers = crate::accounts::signed_in_providers(Harness::OpenCode).await;
    add_env_providers(Harness::OpenCode, &mut providers);
    opencode_reader_from(&config, providers)
}

fn opencode_reader_from(config: &serde_json::Map<String, Value>, mut providers: Vec<String>) -> Reader {
    let text = |key: &str| config.get(key).and_then(Value::as_str).map(str::to_string);
    let list = |key: &str| {
        config.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>())
    };

    // A provider configured with its own key is signed in as surely as a saved one.
    for id in keyed_providers(config) {
        if !providers.contains(&id) {
            providers.push(id);
        }
    }
    if let Some(disabled) = list("disabled_providers") {
        providers.retain(|p| !disabled.contains(p));
    }
    if let Some(enabled) = list("enabled_providers") {
        providers.retain(|p| enabled.contains(p));
    }

    Reader {
        default_provider: text("model").and_then(|m| m.split_once('/').map(|(p, _)| p.to_string())),
        small_model: text("small_model"),
        providers,
    }
}

/// The providers an OpenCode config gives a key of their own.
pub(crate) fn keyed_providers(config: &serde_json::Map<String, Value>) -> Vec<String> {
    let custom = config.get("provider").and_then(Value::as_object);
    let key = |entry: &Value| entry.pointer("/options/apiKey").and_then(Value::as_str).is_some_and(|key| !key.is_empty());
    let keyed = custom.into_iter().flatten().filter(|(_, entry)| key(entry));
    keyed.map(|(id, _)| id.clone()).collect()
}

fn add_env_providers(harness: Harness, providers: &mut Vec<String>) {
    for (var, provider) in env_providers(harness) {
        if std::env::var_os(var).is_some_and(|v| !v.is_empty()) && !providers.iter().any(|p| p == provider) {
            providers.push(provider.to_string());
        }
    }
}

/// A JSON or JSONC file, or `Null` where it is missing or unreadable.
async fn read_json(path: &std::path::Path) -> Value {
    match tokio::fs::read_to_string(path).await {
        Ok(raw) => serde_json::from_str(&strip_jsonc(&raw)).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}

/// JSONC as JSON: comments and trailing commas out, strings untouched.
fn strip_jsonc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            (',', _) => {
                let rest: String = chars.clone().collect();
                let next = rest.trim_start();
                if !(next.starts_with('}') || next.starts_with(']')) {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

// models.dev

const CATALOGUE_URL: &str = "https://models.dev/api.json";

/// models.dev changes a few times a week and a pick barely moves with it.
const CATALOGUE_FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// After a failed fetch, the stale copy (or none) stands this long before the
/// next try, so an offline machine is not asking on every job.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

/// The whole file is ~7MB; the trimmed copy under `~/.dray` keeps only what
/// [`cheapest`] reads.
const CACHE_FILE: &str = "models-dev.json";

/// models.dev, trimmed to the rows a pick could ever land on.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Catalogue {
    /// Unix seconds of the last answer, a 304 included.
    fetched_at: u64,
    etag: Option<String>,
    providers: HashMap<String, Vec<Row>>,
}

/// One model: price per million tokens, context, release date.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Row {
    id: String,
    input: f64,
    output: f64,
    context: u64,
    released: String,
}

impl Catalogue {
    fn is_fresh(&self) -> bool {
        now_secs().saturating_sub(self.fetched_at) < CATALOGUE_FRESH_FOR.as_secs()
    }
}

#[derive(Default)]
struct CatalogueState {
    loaded: Option<Arc<Catalogue>>,
    tried_at: Option<Instant>,
}

static CATALOGUE: LazyLock<tokio::sync::Mutex<CatalogueState>> = LazyLock::new(Default::default);

/// The catalogue, refreshed when a day old; a stale copy where the refresh
/// fails, `None` with no copy at all. Held across the fetch, so two jobs at
/// once fetch it once.
async fn catalogue() -> Option<Arc<Catalogue>> {
    let mut state = CATALOGUE.lock().await;
    if state.loaded.is_none() {
        state.loaded = read_cache().await.map(Arc::new);
    }
    // Tests never reach the network.
    let stale = !cfg!(test) && state.loaded.as_ref().is_none_or(|c| !c.is_fresh());
    let may_try = state.tried_at.is_none_or(|at| at.elapsed() >= RETRY_AFTER);
    if stale && may_try {
        state.tried_at = Some(Instant::now());
        let etag = state.loaded.as_ref().and_then(|c| c.etag.clone());
        match fetch(etag.as_deref()).await {
            Ok(Some(fresh)) => state.loaded = Some(Arc::new(fresh)),
            Ok(None) => {
                if let Some(old) = state.loaded.as_deref() {
                    state.loaded = Some(Arc::new(Catalogue { fetched_at: now_secs(), ..old.clone() }));
                }
            }
            Err(err) => eprintln!("[cheap model] models.dev: {err:#}"),
        }
        if let Some(current) = state.loaded.as_deref() {
            if let Err(err) = write_cache(current).await {
                eprintln!("[cheap model] saving models.dev: {err:#}");
            }
        }
    }
    state.loaded.clone()
}

async fn cache_path() -> Result<std::path::PathBuf> {
    Ok(crate::store::get_home_app_dir().await?.join(CACHE_FILE))
}

async fn read_cache() -> Option<Catalogue> {
    let raw = tokio::fs::read(cache_path().await.ok()?).await.ok()?;
    serde_json::from_slice(&raw).ok()
}

/// Written beside and renamed over, so a reader never sees half a file.
async fn write_cache(catalogue: &Catalogue) -> Result<()> {
    let path = cache_path().await?;
    let tmp = path.with_extension("json.tmp");
    tokio::fs::write(&tmp, serde_json::to_vec(catalogue)?).await?;
    tokio::fs::rename(&tmp, &path).await?;
    Ok(())
}

/// The catalogue off models.dev, or `None` where it answered 304 to `etag`.
async fn fetch(etag: Option<&str>) -> Result<Option<Catalogue>> {
    let mut request = crate::http().get(CATALOGUE_URL).timeout(Duration::from_secs(30));
    if let Some(etag) = etag {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }
    let response = request.send().await.context("couldn't reach models.dev")?;
    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(None);
    }
    let response = response.error_for_status().context("models.dev refused")?;
    let etag = response.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
    let body = response.bytes().await.context("models.dev's answer broke off")?;
    let raw: Value = serde_json::from_slice(&body).context("models.dev answered something other than JSON")?;
    Ok(Some(Catalogue { fetched_at: now_secs(), etag, providers: trim(&raw) }))
}

/// Every provider's rows that a pick could land on. Read field by field, so a
/// model whose shape moved costs that model alone.
fn trim(raw: &Value) -> HashMap<String, Vec<Row>> {
    let Some(providers) = raw.as_object() else { return HashMap::new() };
    providers
        .iter()
        .map(|(id, provider)| {
            let rows = provider
                .get("models")
                .and_then(Value::as_object)
                .map(|models| models.iter().filter_map(|(id, m)| row(id, m)).collect())
                .unwrap_or_default();
            (id.clone(), rows)
        })
        .collect()
}

fn row(id: &str, m: &Value) -> Option<Row> {
    let speaks_text = |side: &str| {
        m.pointer(&format!("/modalities/{side}"))
            .and_then(Value::as_array)
            .is_none_or(|a| a.iter().any(|v| v == "text"))
    };
    let usable = m.get("tool_call").and_then(Value::as_bool) == Some(true)
        && m.get("status").and_then(Value::as_str) != Some("deprecated")
        && speaks_text("input")
        && speaks_text("output");
    if !usable {
        return None;
    }
    let cost = m.get("cost")?;
    Some(Row {
        id: m.get("id").and_then(Value::as_str).unwrap_or(id).to_string(),
        input: cost.get("input")?.as_f64()?,
        output: cost.get("output")?.as_f64()?,
        context: m.pointer("/limit/context").and_then(Value::as_u64).unwrap_or(0),
        released: m.get("release_date").and_then(Value::as_str).unwrap_or_default().to_string(),
    })
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reader(providers: &[&str]) -> Reader {
        Reader { providers: providers.iter().map(|p| p.to_string()).collect(), ..Default::default() }
    }

    fn row(id: &str, input: f64, output: f64, context: u64, released: &str) -> Row {
        Row { id: id.into(), input, output, context, released: released.into() }
    }

    fn catalogue(provider: &str, rows: Vec<Row>) -> Catalogue {
        Catalogue { providers: HashMap::from([(provider.to_string(), rows)]), ..Default::default() }
    }

    #[test]
    fn a_popular_provider_gets_its_measured_pick() {
        assert_eq!(
            choose(Harness::Pi, &reader(&["vercel-ai-gateway"]), None, None),
            Some(Pick::new("vercel-ai-gateway", "openai/gpt-6-luna"))
        );
        assert_eq!(choose(Harness::OpenCode, &reader(&["vercel"]), None, None), Some(Pick::new("vercel", "openai/gpt-6-luna")));
        assert_eq!(choose(Harness::Pi, &reader(&["openai-codex"]), None, None), Some(Pick::new("openai-codex", "gpt-6-luna")));
        assert_eq!(choose(Harness::OpenCode, &reader(&["opencode-go"]), None, None), Some(Pick::new("opencode-go", "gpt-6-luna")));
    }

    #[test]
    fn a_subscription_beats_a_metered_provider() {
        let both = reader(&["vercel-ai-gateway", "anthropic", "openai-codex"]);
        assert_eq!(choose(Harness::Pi, &both, None, None).unwrap().provider, "openai-codex");
    }

    #[test]
    fn the_readers_default_provider_goes_first() {
        let cat = catalogue("anthropic", vec![row("claude-haiku-5-5", 0.1, 0.5, 1_000_000, "2026-10-07")]);
        let mut r = reader(&["vercel-ai-gateway", "anthropic"]);
        r.default_provider = Some("anthropic".into());
        assert_eq!(choose(Harness::Pi, &r, Some(&cat), None), Some(Pick::new("anthropic", "claude-haiku-5-5")));
    }

    #[test]
    fn a_default_provider_not_signed_in_is_skipped() {
        let mut r = reader(&["vercel"]);
        r.default_provider = Some("anthropic".into());
        assert_eq!(choose(Harness::OpenCode, &r, None, None).unwrap().provider, "vercel");
    }

    #[test]
    fn opencodes_small_model_wins() {
        let mut r = reader(&["vercel"]);
        r.small_model = Some("anthropic/claude-haiku-5-5".into());
        assert_eq!(choose(Harness::OpenCode, &r, None, None), Some(Pick::new("anthropic", "claude-haiku-5-5")));
    }

    #[test]
    fn another_provider_takes_the_cheapest_fitting_model() {
        let cat = catalogue(
            "mistral",
            vec![
                row("free-promo", 0.0, 0.0, 128_000, "2026-11-01"),
                row("tiny-context", 0.01, 0.01, 8_000, "2026-01-01"),
                row("small", 0.1, 0.3, 128_000, "2026-01-01"),
                row("small-newer", 0.1, 0.3, 128_000, "2026-06-01"),
                row("large", 2.0, 6.0, 128_000, "2026-06-01"),
            ],
        );
        assert_eq!(choose(Harness::Pi, &reader(&["mistral"]), Some(&cat), None), Some(Pick::new("mistral", "small-newer")));
    }

    #[test]
    fn nothing_fits_falls_back_to_the_default() {
        let cat = catalogue("mistral", vec![row("free-promo", 0.0, 0.0, 128_000, "2026-11-01")]);
        assert_eq!(choose(Harness::Pi, &reader(&["mistral", "unheard-of"]), Some(&cat), None), None);
        assert_eq!(choose(Harness::Pi, &reader(&["mistral"]), None, None), None);
        assert_eq!(choose(Harness::OpenCode, &reader(&[]), None, None), None);
    }

    #[test]
    fn pi_names_the_gateway_by_models_devs_id() {
        let cat = catalogue("vercel", vec![row("cheap/one", 0.05, 0.1, 128_000, "2026-01-01")]);
        let served = HashMap::from([("vercel-ai-gateway".to_string(), vec!["cheap/one".to_string()])]);
        // The measured pick is not in pi's list, so the catalogue's is taken.
        assert_eq!(
            choose(Harness::Pi, &reader(&["vercel-ai-gateway"]), Some(&cat), Some(&served)),
            Some(Pick::new("vercel-ai-gateway", "cheap/one"))
        );
    }

    #[test]
    fn a_model_pi_does_not_list_is_passed_over() {
        let cat = catalogue(
            "mistral",
            vec![row("unlisted", 0.01, 0.01, 128_000, "2026-01-01"), row("listed", 0.2, 0.6, 128_000, "2026-01-01")],
        );
        let served = HashMap::from([("mistral".to_string(), vec!["listed".to_string()])]);
        assert_eq!(choose(Harness::Pi, &reader(&["mistral"]), Some(&cat), Some(&served)), Some(Pick::new("mistral", "listed")));
    }

    #[test]
    fn opencode_config_names_default_small_model_and_providers() {
        let config = json!({
            "model": "anthropic/claude-sonnet-5-5",
            "small_model": "anthropic/claude-haiku-5-5",
            "provider": {"mistral": {"options": {"apiKey": "{env:MISTRAL}"}}, "local": {"options": {}}},
            "disabled_providers": ["vercel"],
        });
        let r = opencode_reader_from(config.as_object().unwrap(), vec!["vercel".into(), "anthropic".into()]);
        assert_eq!(r.default_provider.as_deref(), Some("anthropic"));
        assert_eq!(r.small_model.as_deref(), Some("anthropic/claude-haiku-5-5"));
        assert_eq!(r.providers, vec!["anthropic", "mistral"]);
    }

    /// models.dev for real: what it costs to read, and what it picks for a few
    /// providers no table here names.
    #[tokio::test]
    #[ignore]
    async fn reads_models_dev() {
        let started = Instant::now();
        let fresh = fetch(None).await.unwrap().expect("a first fetch is never a 304");
        let trimmed = serde_json::to_vec(&fresh).unwrap().len();
        println!("fetched in {}ms, {} providers, {trimmed} bytes trimmed", started.elapsed().as_millis(), fresh.providers.len());
        assert!(fetch(fresh.etag.as_deref()).await.unwrap().is_none(), "the etag answers 304");
        for provider in ["anthropic", "openai", "google", "mistral", "deepseek", "openrouter", "groq", "xai", "opencode", "vercel"] {
            let pick = choose(Harness::OpenCode, &reader(&[provider]), Some(&fresh), None);
            println!("{provider}: {:?}", pick.map(|p| p.model));
        }
    }

    #[test]
    fn jsonc_reads_as_json() {
        let raw = r#"{
            // a comment
            "a": "http://x/*not*/", /* block */
            "b": [1, 2,],
        }"#;
        let v: Value = serde_json::from_str(&strip_jsonc(raw)).unwrap();
        assert_eq!(v, json!({"a": "http://x/*not*/", "b": [1, 2]}));
    }

    #[test]
    fn the_catalogue_keeps_only_usable_rows() {
        let raw = json!({
            "openai": {"models": {
                "gpt-6-luna": {"id": "gpt-6-luna", "tool_call": true, "cost": {"input": 0.1, "output": 0.5},
                    "limit": {"context": 1_050_000}, "release_date": "2026-09-22",
                    "modalities": {"input": ["text", "image"], "output": ["text"]}},
                "old": {"id": "old", "tool_call": true, "status": "deprecated", "cost": {"input": 0.05, "output": 0.4}},
                "embed": {"id": "embed", "tool_call": false, "cost": {"input": 0.02, "output": 0}},
                "image": {"id": "image", "tool_call": true, "cost": {"input": 1, "output": 1},
                    "modalities": {"input": ["text"], "output": ["image"]}},
                "unpriced": {"id": "unpriced", "tool_call": true},
                "odd": "not a model",
            }},
            "broken": {"models": 4},
        });
        let trimmed = trim(&raw);
        let ids: Vec<&str> = trimmed["openai"].iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["gpt-6-luna"]);
        assert!(trimmed["broken"].is_empty());
    }
}

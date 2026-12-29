//! Which accounts each agent CLI is signed in as, asked of the CLIs themselves.
//!
//! Every one of the five keeps its own credential store. Four answer a status
//! question on the command line and grok's is read off its file, so the
//! Accounts tab is five probes and a row each — all of them under 250ms, which
//! is why nothing here is cached: the reader is on that page because they are
//! about to change a login.
//!
//! Interactive sign-in opens a terminal and the page re-reads afterwards.
//! On a server, Codex prints a device code so the browser can run elsewhere.
//! API keys bypass the terminal where the CLI supports it:
//! `codex login --with-api-key` reads one off stdin, and pi's own store is a
//! JSON file this module writes, since `pi auth login --api-key` wants a
//! terminal too. Everything else is a terminal.
//!
//! Dray keeps no copy of any key. A pasted one is handed to the CLI's own store
//! and dropped — a second store here would be free to disagree with the one the
//! CLI actually reads.

use crate::binpath;
use crate::harness::{agent_path, Harness};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use ts_rs::TS;

/// How long any one probe may take before its row reads as unknown.
///
/// Generous against the ~250ms the four spawned ones measure at, because the
/// cost of being wrong is asymmetric: a slow machine drawing "couldn't ask" about a perfectly
/// good login is worse than a tab that takes a moment. A hung CLI still cannot
/// hold the tab, since every probe runs under this.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// fx's providers, which are a closed set of three and spelled two ways.
///
/// `fx login`/`fx logout` take the short name; `fx status --json` reports the
/// long one in `connected_providers`. Both are needed and neither can be
/// derived from the other, so they are written down together — the pair is what
/// a test pins.
const FX_PROVIDERS: [(&str, &str, &str); 3] = [
    ("vercel", "vercel-ai-gateway", "Vercel AI Gateway"),
    ("codex", "codex", "Codex"),
    ("grok", "grok", "Grok"),
];

/// One of pi's providers: its id, its name, and **which ways in it actually
/// has**.
///
/// The last two are the whole reason this is a table rather than a list of
/// names. **Eight of pi's providers have OAuth and the rest do not**, and
/// `openai-codex` has OAuth and *no* key — so offering the same pair on every
/// row, which the first draft did, drew a sign-in button for thirty providers
/// that have none and a key field for the one that cannot take one. Both are
/// controls that end in a refusal.
///
/// Read out of pi's own provider definitions (`auth:{apiKey:…,oauth:…}`),
/// which is a compile-time seed and not an authority: pi publishes no list —
/// `get_available_models` names only what is configured and its rpc has no
/// providers method — so **the reader can type past this** and `pi auth check`
/// decides, answering `provider_not_found` for a name pi does not know. The
/// first draft guessed twelve names and got `moonshot` wrong (it is
/// `moonshotai`), which is exactly why the validator rather than the table is
/// what refuses.
///
/// A row with neither way in is one whose credential is *structured* rather
/// than a key — Bedrock's AWS pair, Vertex's service account, Cloudflare's
/// account-and-token. [`providers_of`] drops those from the offer rather than
/// drawing a key field that would write something pi cannot use, and they stay
/// here so a row for one still draws its name.
struct PiProvider {
    id: &'static str,
    label: &'static str,
    oauth: bool,
    api_key: bool,
}

const fn pi_entry(id: &'static str, label: &'static str, oauth: bool, api_key: bool) -> PiProvider {
    PiProvider {
        id,
        label,
        oauth,
        api_key,
    }
}

const PI_PROVIDERS: [PiProvider; 41] = [
    pi_entry("amazon-bedrock", "Amazon Bedrock", false, false),
    pi_entry("ant-ling", "Ant Ling", false, true),
    pi_entry("anthropic", "Anthropic", true, true),
    pi_entry("azure", "Azure", false, true),
    pi_entry("baseten", "Baseten", false, true),
    pi_entry("cerebras", "Cerebras", false, true),
    pi_entry("cloudflare-ai-gateway", "Cloudflare AI Gateway", false, false),
    pi_entry("cloudflare-workers-ai", "Cloudflare Workers AI", false, false),
    pi_entry("deepseek", "DeepSeek", false, true),
    pi_entry("fireworks", "Fireworks", false, true),
    pi_entry("github-copilot", "GitHub Copilot", true, true),
    pi_entry("google", "Google", false, true),
    pi_entry("google-vertex", "Google Vertex AI", false, false),
    pi_entry("groq", "Groq", false, true),
    pi_entry("huggingface", "Hugging Face", false, true),
    pi_entry("kimi-coding", "Kimi For Coding", true, true),
    pi_entry("meta", "Meta", true, true),
    pi_entry("minimax", "MiniMax", false, true),
    pi_entry("minimax-cn", "MiniMax CN", false, true),
    pi_entry("mistral", "Mistral", false, true),
    pi_entry("moonshotai", "Moonshot AI", false, true),
    pi_entry("moonshotai-cn", "Moonshot AI CN", false, true),
    pi_entry("nvidia", "NVIDIA", false, true),
    pi_entry("openai", "OpenAI", true, true),
    // OAuth and nothing else — a ChatGPT subscription, which is not a thing
    // anybody holds a key for. pi's own label since `openai` took the same
    // sign-in (0.99).
    pi_entry("openai-codex", "OpenAI Codex (legacy)", true, false),
    pi_entry("opencode", "OpenCode Zen", false, true),
    pi_entry("opencode-go", "OpenCode Go", false, true),
    pi_entry("openrouter", "OpenRouter", true, true),
    pi_entry("qwen-token-plan", "Qwen Token Plan", false, true),
    pi_entry("qwen-token-plan-cn", "Qwen Token Plan CN", false, true),
    pi_entry("qwen-token-plan-individual", "Qwen Token Plan Individual", false, true),
    pi_entry("together", "Together", false, true),
    pi_entry("typesafe", "TypeSafe", false, true),
    pi_entry("vercel-ai-gateway", "Vercel AI Gateway", false, true),
    pi_entry("xai", "xAI", true, true),
    pi_entry("xiaomi", "Xiaomi", false, true),
    pi_entry("xiaomi-token-plan-ams", "Xiaomi Token Plan AMS", false, true),
    pi_entry("xiaomi-token-plan-cn", "Xiaomi Token Plan CN", false, true),
    pi_entry("xiaomi-token-plan-sgp", "Xiaomi Token Plan SGP", false, true),
    pi_entry("zai", "Z.AI", false, true),
    pi_entry("zai-coding-cn", "Z.AI Coding CN", false, true),
];

/// pi's entry for a provider, where this build knows one.
fn pi_known(provider: &str) -> Option<&'static PiProvider> {
    PI_PROVIDERS.iter().find(|entry| entry.id == provider)
}

/// A way of signing in, as an offer the reader picks between.
///
/// The axis every one of these CLIs has and none of them calls the same thing:
/// Codex is ChatGPT-or-API-key, Claude is subscription-or-Console, grok is
/// browser-or-device-code, pi and fx are OAuth-or-key per provider. Modelled
/// once here so the tab asks one question rather than five differently-shaped
/// ones.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AuthOption {
    /// Closed per harness — `add_agent_account` matches on it and refuses anything
    /// else, which is what keeps a frontend string out of a command line.
    pub id: String,
    pub label: String,
    /// Whether taking it means pasting a key here. `false` means the reader
    /// runs [`command`](Self::command) themselves.
    pub needs_key: bool,
    /// The command to run, spelled the way the reader would type it, for every
    /// option Dray cannot carry out.
    ///
    /// **Shown, copyable, and run by [`run_agent_login`] on the reader's say
    /// so.** Every one of these is built in [`auth_options`], which is what
    /// makes running it safe: the frontend names an option id and the string is
    /// looked up here. The one typed word that reaches it, pi's provider, has
    /// passed [`plausible_provider`] first. The
    /// string is still drawn, since a reader is owed sight of what a button is
    /// about to run in their shell.
    pub command: Option<String>,
    /// What the reader should know before picking it — where it bills, or what
    /// they will have to do once they are in the terminal.
    pub hint: Option<String>,
}

/// A provider to offer in the Add-account flow.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct ProviderChoice {
    pub id: String,
    pub label: String,
}

/// One credential a harness holds, which for two of them is one of several.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// The provider this row is about, in the CLI's own spelling — what
    /// `fx login <it>` takes and what `pi auth check --provider <it>` answers
    /// for. `None` for the two harnesses that hold one credential and need no
    /// name for it.
    pub provider: Option<String>,
    /// What to call it on screen. Separate from `provider` because the wire
    /// spelling is not a label: `vercel-ai-gateway` is a slug, not a heading.
    pub label: String,
    pub state: AccountState,
    /// Who this is — an email and plan for Claude, the CLI's own sentence for
    /// Codex — or why it isn't anybody.
    pub detail: Option<String>,
    /// **How** it is signed in, where the CLI says: "ChatGPT subscription",
    /// "API key", "OAuth". Drawn separately from `detail` because it is the
    /// thing the ⋯ menu offers to change, so a reader comparing the row to the
    /// menu should not have to find it inside a sentence.
    pub auth_type: Option<String>,
    /// Whether this one can be signed out without a terminal. Per *account*
    /// rather than per harness, since fx signs out one provider at a time where
    /// Claude and Codex sign out the only credential they hold.
    pub can_sign_out: bool,
    /// Whether there is more than one way to hold this credential.
    ///
    /// What the ⋯ menu's wording turns on: with one method there is nothing to
    /// *change*, so offering "change sign-in method" on fx's Codex or Grok rows
    /// — a subscription and nothing else — named an action the form cannot
    /// carry out. Those rows say **Reauthorize** instead, which is the thing a
    /// reader with an expired token actually wants and the only thing one
    /// method allows.
    pub can_change_method: bool,
    /// Whether the credential is held by something Dray cannot drive — a pi
    /// extension's provider, which signs in its own way. Such a row offers no
    /// Sign in, Reauthorize or Sign out, since none of them would reach it.
    pub signs_in_elsewhere: bool,
}

/// Whether a credential will serve.
///
/// Three-valued rather than a bool, and the third is the one that earns it: a
/// probe that could not run at all must not read as *signed out*, which would
/// send the reader to fix a login that was never broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum AccountState {
    LoggedIn,
    LoggedOut,
    Unknown,
}

/// One harness's whole answer: can it run here, who is it, and what may be added.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AgentAccounts {
    pub harness: Harness,
    pub label: String,
    /// Whether there is a CLI to ask at all. `false` leaves `accounts` empty —
    /// the tab draws the install cure there instead, which is the same
    /// distinction [`crate::AgentAvailability`] makes for the composer.
    pub installed: bool,
    pub accounts: Vec<Account>,
    /// Providers the Add-account flow offers. Empty for a harness holding one
    /// credential, and for pi it is a shortlist the reader may type past — see
    /// [`PI_PROVIDERS`].
    pub providers: Vec<ProviderChoice>,
    /// Whether a provider outside `providers` may be typed. pi alone, since pi
    /// is the only one whose list this build cannot know the whole of.
    pub provider_freeform: bool,
    pub login_hint: Option<String>,
    /// Why the probe said nothing, where it failed outright. Drawn under the
    /// rows rather than swallowed, or a harness with no accounts and no
    /// sentence reads as one nobody has ever signed into.
    pub error: Option<String>,
}

/// Every harness, asked at once, in the directory the agents themselves run in.
///
/// Concurrent because they are independent and serial would spend the sum of
/// four spawns on an answer that costs the slowest one.
///
/// **`cwd` is the session's, and asking there is the whole point**: a CLI
/// resolves its own config against the directory it is started in, so "who is
/// this agent running as" has to be asked where the agent runs or the tab can
/// answer for a context the session never uses. It is the same directory
/// [`run_agent_login`] opens its terminal in, so the read and the write cannot
/// disagree about which project is being signed into. Empty is ordinary: the
/// new-task composer has no session yet.
///
/// Uncached and re-asked on every open: the reader arrives at the Accounts tab
/// *because* they are about to change a login, so a cached answer would be
/// stale exactly when it is being read.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn agent_accounts(cwd: String) -> Vec<AgentAccounts> {
    futures_util::future::join_all(Harness::ALL.map(|harness| one(harness, &cwd))).await
}

async fn one(harness: Harness, cwd: &str) -> AgentAccounts {
    let installed = binpath::agent_installed(harness).await;

    // OpenCode 2 lists its providers itself, so one ask answers both the rows
    // and what Add offers.
    if installed && harness == Harness::OpenCode && binpath::opencode_v2().await {
        let (accounts, providers, error) = match opencode_integrations(cwd).await {
            Ok(all) => (own_keys(opencode_rows(&all)).await, opencode_providers(&all), None),
            Err(err) => (Vec::new(), Vec::new(), Some(format!("{err:#}"))),
        };
        return AgentAccounts {
            harness,
            label: harness.label().to_string(),
            installed,
            accounts,
            providers,
            provider_freeform: false,
            login_hint: harness.login_hint().map(str::to_string),
            error,
        };
    }

    let (accounts, error) = if installed {
        match probe(harness, cwd).await {
            Ok(accounts) => (accounts, None),
            // `{:#}` rather than `to_string`, which on an anyhow chain prints
            // the outermost context alone — the same trap the dictation
            // failure message documents.
            Err(err) => (Vec::new(), Some(format!("{err:#}"))),
        }
    } else {
        (Vec::new(), None)
    };

    AgentAccounts {
        harness,
        label: harness.label().to_string(),
        installed,
        accounts,
        providers: providers_of(harness),
        provider_freeform: matches!(harness, Harness::Pi | Harness::Omp),
        login_hint: harness.login_hint().map(str::to_string),
        error,
    }
}

/// What the Add-account flow offers to sign into.
///
/// pi's list drops the providers whose credential is *structured* rather than a
/// key or a sign-in — see [`PI_PROVIDERS`] — since there is no way in this tab
/// could offer for one, and a row that can be picked and then offers no method
/// is a dead end two clicks deep.
pub fn providers_of(harness: Harness) -> Vec<ProviderChoice> {
    let choice = |id: &str, label: &str| ProviderChoice {
        id: id.to_string(),
        label: label.to_string(),
    };

    match harness {
        Harness::Fx => FX_PROVIDERS
            .iter()
            .map(|(arg, _, label)| choice(arg, label))
            .collect(),
        Harness::Pi => PI_PROVIDERS
            .iter()
            .filter(|entry| entry.oauth || entry.api_key)
            .map(|entry| choice(entry.id, entry.label))
            .collect(),
        // One credential, so there is nothing to pick between. OpenCode serves
        // dozens of providers and its own login asks which.
        // omp's own login lists its hundred-odd providers and asks.
        Harness::ClaudeCode
        | Harness::Codex
        | Harness::Grok
        | Harness::OpenCode
        | Harness::Omp
        | Harness::Antigravity
        | Harness::Acp(_)
        | Harness::Other(_) => Vec::new(),
    }
}

/// The ways into one harness — and, where it has several credentials, into one
/// of its providers.
///
/// The list is the whole of what `add_agent_account` will accept, so a frontend
/// cannot ask for a flow this build did not offer. It is also **per provider**
/// wherever the harness is, which is the correction that matters most here: pi
/// offers OAuth on eight of its providers and a key on all but five, and
/// drawing the same pair on every row promised a sign-in most do not have.
pub fn auth_options(harness: Harness, provider: Option<&str>) -> Vec<AuthOption> {
    options(harness, provider, headless())
}

/// Whether this server answers for a machine with no browser on it.
///
/// A `dray-serve` is a server the reader reaches over SSH, so a browser pi
/// opens there opens nowhere they can see. An app's own server runs where the
/// reader sits.
fn headless() -> bool {
    !crate::serve::beside_app()
}

/// The command to show and copy when a login expires on this machine.
pub(crate) fn notice_login_command(harness: Harness) -> &'static str {
    default_login_command(harness, headless())
}

fn default_login_command(harness: Harness, headless: bool) -> &'static str {
    match harness {
        Harness::Codex if headless => "codex login --device-auth",
        _ => harness.login_command(),
    }
}

/// pi's sign-in before 1.5.1, which only its TUI could start.
const PI_TUI_HINT: &str = "Type /login in pi, then pick the provider.";

/// [`auth_options`] for a machine with or without a browser, which is the one
/// thing [`login_command`]'s caller knows and the build it runs in does not.
fn options(harness: Harness, provider: Option<&str>, headless: bool) -> Vec<AuthOption> {
    let option = |id: &str, label: &str, command: Option<&str>, hint: Option<&str>| AuthOption {
        id: id.to_string(),
        label: label.to_string(),
        needs_key: command.is_none(),
        command: command.map(str::to_string),
        hint: hint.map(str::to_string),
    };

    match harness {
        // `claude auth login` takes `--claudeai` (its default) or `--console`,
        // and **both are browser flows** — there is no key form — so neither
        // offers a field. Worth listing as two anyway: they bill differently,
        // which is exactly the thing this control exists to make visible.
        Harness::ClaudeCode => vec![
            option(
                "claudeai",
                "Claude subscription",
                Some("claude auth login"),
                None,
            ),
            option(
                "console",
                "Anthropic Console",
                Some("claude auth login --console"),
                Some("Billed per token against your Console account."),
            ),
            // Claude has no command that takes a key, so Dray keeps it in its
            // Vault and points Claude's `apiKeyHelper` at the file.
            option("api_key", "Anthropic API key", None, None),
        ],
        // The one CLI of the five with a real non-interactive key path, which
        // is why its second option takes a field where every other terminal
        // route here takes a command.
        Harness::Codex => vec![
            option("chatgpt", "ChatGPT subscription", Some(default_login_command(harness, headless)), None),
            option(
                "api_key",
                "OpenAI API key",
                None,
                Some("Billed per token. Replaces the ChatGPT sign-in until you sign in again."),
            ),
        ],
        // pi: whatever *this* provider actually has. `pi auth login <p>`
        // (pi 1.5.1) signs in and exits, but only for a named provider, so
        // without one the command opens pi and the hint carries the rest. An
        // older pi is caught by [`installed_options`], which can spawn one.
        Harness::Pi => {
            let entry = provider.and_then(pi_known);
            let mut options = Vec::new();

            // An unknown provider is one the reader typed and pi may well
            // know — this build simply has no entry for it — so both ways in
            // are offered rather than none. Over-offering costs a refusal from
            // pi; under-offering makes a provider added after this build
            // unreachable, which is the same reading the shortlist takes.
            if entry.is_none_or(|entry| entry.oauth) {
                // `--no-browser` is safe on a provider whose only way in is the
                // browser: pi prints the link rather than opening it.
                // A name that fails the shape check falls back to bare `pi`,
                // since the line is copyable and the copy is never re-checked.
                let shell = provider.filter(|provider| plausible_provider(provider)).map(|provider| {
                    format!("pi auth login {provider}{}", if headless { " --no-browser" } else { "" })
                });
                options.push(match shell.as_deref() {
                    Some(command) => option(
                        "oauth",
                        "Sign in with the provider",
                        Some(command),
                        headless.then_some("pi prints a link or code to finish in your browser."),
                    ),
                    None => option("oauth", "Sign in with the provider", Some("pi"), Some(PI_TUI_HINT)),
                });
            }
            if entry.is_none_or(|entry| entry.api_key) {
                options.push(option("api_key", "API key", None, None));
            }
            options
        }
        // fx's gateway key has a setup command of its own; the other two are
        // sign-ins and nothing else. `fx setup` takes no flags and asks for the
        // key itself, so even that half is a command rather than a field.
        Harness::Fx if provider == Some("vercel") => vec![
            option("oauth", "Vercel account", Some("fx login vercel"), None),
            option(
                "gateway_key",
                "AI Gateway key",
                Some("fx setup"),
                Some("fx asks for the key itself."),
            ),
        ],
        Harness::Fx => vec![option(
            "oauth",
            "Sign in",
            Some(match provider {
                Some("codex") => "fx login codex",
                Some("grok") => "fx login grok",
                _ => "fx login",
            }),
            None,
        )],
        // Two browser flows against `auth.x.ai` and no key form at all: the
        // `XAI_API_KEY` route is an environment variable the reader exports for
        // themselves, which is not a credential Dray could save anywhere. Listed
        // as two because the device flow is the only way in on a machine with no
        // browser, and a reader on one has no other route to find.
        Harness::Grok => vec![
            option("oauth", "Grok account", Some("grok login"), None),
            option(
                "device",
                "Device code",
                Some("grok login --device-auth"),
                Some("For a machine with no browser. Finish the sign-in elsewhere."),
            ),
        ],
        // `-p` skips OpenCode's provider picker; without a provider it asks.
        Harness::OpenCode => {
            let command = match provider.filter(|provider| plausible_provider(provider)) {
                Some(provider) => format!("opencode auth login -p {provider}"),
                None => "opencode auth login".to_string(),
            };
            vec![option("oauth", "Sign in", Some(&command), Some("OpenCode asks for a key or opens a sign-in."))]
        }
        // agy has no login subcommand: run bare, it signs in before anything
        // else. Over SSH it prints a link and takes the code back.
        Harness::Antigravity => vec![option("oauth", "Google account", Some("agy"), None)],
        // `omp login` asks for the provider where none is named, and takes a
        // key or opens a sign-in by what that provider wants. A pasted key
        // goes in through `omp auth import`, for a provider the reader names.
        Harness::Omp => {
            let command = match provider.filter(|provider| plausible_provider(provider)) {
                Some(provider) => format!("omp login {provider}"),
                None => "omp login".to_string(),
            };
            vec![
                option("oauth", "Sign in", Some(&command), Some("omp asks for a key or opens a sign-in.")),
                option("api_key", "API key", None, None),
            ]
        }
        Harness::Acp(_) | Harness::Other(_) => Vec::new(),
    }
}

async fn probe(harness: Harness, cwd: &str) -> anyhow::Result<Vec<Account>> {
    match harness {
        Harness::ClaudeCode => claude(cwd).await,
        Harness::Codex => codex(cwd).await,
        Harness::Pi => pi(cwd).await,
        Harness::Omp => crate::harness::omp::accounts::rows().await,
        Harness::Fx => fx(cwd).await,
        Harness::Grok => grok().await,
        Harness::OpenCode => opencode().await,
        Harness::Antigravity => antigravity(cwd).await,
        // Nothing to ask: this build cannot name the CLI, let alone drive it.
        Harness::Acp(_) | Harness::Other(_) => Ok(Vec::new()),
    }
}

/// A row whose sign-in is kept in a keyring that wants its password first.
const KEYRING_LOCKED: &str = "The keyring is locked, so its sign-in can't be read";

/// What a CLI said, on whichever stream it chose to say it.
struct Said {
    ok: bool,
    out: String,
    err: String,
    /// The keyring wants its password, so the CLI was not let ask it.
    keyring_locked: bool,
}

impl From<std::process::Output> for Said {
    fn from(output: std::process::Output) -> Self {
        Said {
            ok: output.status.success(),
            out: String::from_utf8_lossy(&output.stdout).trim().to_string(),
            err: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            keyring_locked: false,
        }
    }
}

impl Said {
    /// Success, else the CLI's own sentence, else `fallback`.
    fn or_refused(self, fallback: String) -> Result<(), String> {
        if self.ok {
            return Ok(());
        }
        Err(if self.err.is_empty() { fallback } else { self.err })
    }
}

/// Runs a CLI and hands back both streams, whatever it exited with.
///
/// Two things here are measured rather than assumed, and each cost a wrong row
/// before it was. **The status is not checked**: a signed-out CLI reports
/// through a non-zero exit with the answer still on a stream, so treating
/// non-zero as failure turns "not signed in" into "could not ask". And **both
/// streams come back**, because `codex login status` writes its one sentence to
/// **stderr** — stdout is empty — where the other three answer on stdout. A
/// reader of stdout alone gets a correct yes/no from Codex and no identity at
/// all, which is the half of the row worth having.
async fn run(harness: Harness, args: &[&str], cwd: &str) -> anyhow::Result<Said> {
    finish(harness, command(harness, args, cwd).await).await
}

/// [`run`], for a question alone: off a keyring that would ask for a password.
/// Signing out goes through `run`, since that prompt is the reader's to answer.
async fn look(harness: Harness, args: &[&str], cwd: &str) -> anyhow::Result<Said> {
    let mut command = command(harness, args, cwd).await;
    let keyring_locked = crate::keyring::keep_quiet(&mut command).await == crate::keyring::Keyring::Locked;
    Ok(Said { keyring_locked, ..finish(harness, command).await? })
}

async fn command(harness: Harness, args: &[&str], cwd: &str) -> tokio::process::Command {
    if harness == Harness::OpenCode {
        crate::harness::opencode::service::touch();
    }
    let bin = binpath::agent_binary(harness).await;
    let mut command = binpath::command(&bin);
    command
        .args(args)
        .env("PATH", agent_path(&bin))
        .stdin(Stdio::null())
        // A timeout drops the future, and without this the child outlives it.
        .kill_on_drop(true);

    // Only where it is still there. A session whose worktree was removed keeps
    // its recorded `cwd`, and spawning into a directory that no longer exists
    // fails with ENOENT before the binary is reached — which would read as the
    // CLI being broken. The process directory is the honest fallback.
    if !cwd.is_empty() && Path::new(cwd).is_dir() {
        command.current_dir(cwd);
    }
    command
}

async fn finish(harness: Harness, mut command: tokio::process::Command) -> anyhow::Result<Said> {
    let output = tokio::time::timeout(PROBE_TIMEOUT, command.output())
        .await
        .map_err(|_| anyhow::anyhow!("{} took too long to answer", harness.label()))?
        .map_err(|err| anyhow::anyhow!("couldn't run {}: {err}", harness.label()))?;

    Ok(output.into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeStatus {
    #[serde(default)]
    logged_in: bool,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    org_name: Option<String>,
    #[serde(default)]
    subscription_type: Option<String>,
    /// `claude.ai` for a subscription, `apiKey` for Console billing — the two
    /// bill differently, which is why it is drawn as the row's auth type rather
    /// than buried in the identity line.
    #[serde(default)]
    auth_method: Option<String>,
}

/// `claude auth status --json`, the richest of the four.
///
/// Every field is optional even though the installed CLI sends them all: this
/// is somebody else's JSON, and a field that moved must cost the detail line
/// rather than the row.
async fn claude(cwd: &str) -> anyhow::Result<Vec<Account>> {
    let stdout = run(Harness::ClaudeCode, &["auth", "status", "--json"], cwd).await?.out;
    let status: ClaudeStatus = serde_json::from_str(&stdout)
        .map_err(|err| anyhow::anyhow!("couldn't read what claude said about its login: {err}"))?;

    // Email first, then the plan, then whose org. The reader asking this is
    // nearly always checking they are not on the other account.
    let detail = [status.email, status.subscription_type, status.org_name]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

    Ok(vec![Account {
        provider: None,
        label: "Anthropic".to_string(),
        state: if status.logged_in {
            AccountState::LoggedIn
        } else {
            AccountState::LoggedOut
        },
        detail: (!detail.is_empty()).then_some(detail),
        auth_type: status.auth_method.map(|method| match method.as_str() {
            "claude.ai" => "Claude subscription".to_string(),
            "apiKey" => "Anthropic Console".to_string(),
            "api_key" | "api_key_helper" => "Anthropic API key".to_string(),
            other => other.to_string(),
        }),
        // `claude auth logout` is a real subcommand, listed by `claude auth
        // --help` beside `login` and `status`.
        can_sign_out: status.logged_in,
        can_change_method: auth_options(Harness::ClaudeCode, None).len() > 1,
        signs_in_elsewhere: false,
    }])
}

/// `codex login status`, which answers in prose and nothing else.
///
/// There is no `--json` (measured: the flag is refused), so the sentence *is*
/// the answer and it is passed through rather than reworded.
///
/// The **auth type comes off disk**, not out of that sentence: `~/.codex/
/// auth.json` carries `auth_mode` beside an `OPENAI_API_KEY` slot, which is the
/// field `login --with-api-key` writes — so it is the honest answer to "what
/// will saving a key change", and the row says it before the reader finds out
/// by being billed differently.
async fn codex(cwd: &str) -> anyhow::Result<Vec<Account>> {
    let said = look(Harness::Codex, &["login", "status"], cwd).await?;
    // **stderr first**, measured: `codex login status` leaves stdout empty and
    // writes "Logged in using ChatGPT" to stderr. stdout is kept as the
    // fallback rather than dropped, since a CLI moving its own output back to
    // the ordinary stream should cost nothing.
    let text = if said.err.is_empty() { said.out } else { said.err };
    // Its login is in the keyring only where its config says so.
    let text = if said.keyring_locked && !said.ok && text.contains("keyring") { KEYRING_LOCKED.to_string() } else { text };
    let state = match codex_state(said.ok, &text) {
        AccountState::LoggedOut if codex_runs_elsewhere().await => AccountState::Unknown,
        state => state,
    };
    let signed_in = state == AccountState::LoggedIn;

    Ok(vec![Account {
        provider: None,
        label: "OpenAI".to_string(),
        state,
        detail: text.lines().next().filter(|line| !line.is_empty()).map(str::to_string),
        auth_type: signed_in.then(codex_auth_mode).flatten(),
        can_sign_out: signed_in,
        can_change_method: auth_options(Harness::Codex, None).len() > 1,
        signs_in_elsewhere: false,
    }])
}

/// What Codex's own answer means, in three states rather than two.
///
/// A signed-out `codex` exits non-zero *and* says so in words, so both halves
/// are read — and the third state is what the pair buys. **A non-zero exit that
/// does not say "not logged in" is `Unknown`**, not signed out: a config error
/// or a broken install would otherwise report a perfectly good account as
/// missing and send the reader off to replace a credential that was never the
/// problem. Same reading the dot's third colour exists for.
fn codex_state(ok: bool, text: &str) -> AccountState {
    if text.to_lowercase().contains("not logged in") {
        AccountState::LoggedOut
    } else if ok {
        AccountState::LoggedIn
    } else {
        AccountState::Unknown
    }
}

/// Whether Codex is set to run on a provider other than OpenAI, which its login
/// says nothing about.
async fn codex_runs_elsewhere() -> bool {
    let home = match std::env::var_os("CODEX_HOME").filter(|home| !home.is_empty()) {
        Some(home) => Some(PathBuf::from(home)),
        None => std::env::home_dir().map(|home| home.join(".codex")),
    };
    let Some(home) = home else { return false };
    let config = tokio::fs::read_to_string(home.join("config.toml")).await;
    config.is_ok_and(|config| names_own_provider(&config))
}

/// Whether a Codex config's top level names a `model_provider` that isn't OpenAI.
fn names_own_provider(config: &str) -> bool {
    let top = config.lines().map(str::trim).take_while(|line| !line.starts_with('['));
    top.filter_map(|line| line.split_once('='))
        .filter(|(key, _)| key.trim() == "model_provider")
        .filter_map(|(_, value)| value.trim().split(['"', '\'']).nth(1))
        .any(|provider| provider != "openai")
}

/// How Codex is signed in, read off its own credential file.
///
/// Read rather than asked because `codex login status` names the *account* kind
/// in prose and `auth_mode` is the field that actually decides, and it is the
/// one a saved key moves. Only the mode is read — the tokens beside it are not
/// touched and never leave this function.
fn codex_auth_mode() -> Option<String> {
    let raw = std::fs::read_to_string(std::env::home_dir()?.join(".codex/auth.json")).ok()?;
    let mode = serde_json::from_str::<Value>(&raw)
        .ok()?
        .get("auth_mode")?
        .as_str()?
        .to_string();

    Some(match mode.as_str() {
        "chatgpt" => "ChatGPT subscription".to_string(),
        "apikey" | "api_key" => "OpenAI API key".to_string(),
        other => other.to_string(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PiCheck {
    status: String,
    #[serde(default)]
    auth_type: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

impl PiCheck {
    fn is_unknown_provider(&self) -> bool {
        self.status != "ready" && self.reason.as_deref() == Some("provider_not_found")
    }
}

/// pi, one row per provider it already serves models for.
///
/// **No provider table decides what is *drawn* here**, for the reason
/// `pi/models.rs` gives about its own list: which providers exist is the
/// reader's business, not a constant this build could keep current. So the rows
/// come from the model list Dray already reads. [`PI_PROVIDERS`] is a different
/// question — what to *offer* — and is a shortlist rather than an authority.
///
/// The model list alone would answer "is it signed in" by omission. It is asked
/// anyway, per provider, because `pi auth check` says *what kind* of credential
/// and, for a provider that is configured but expired, why it will not serve —
/// which the list cannot say at all.
async fn pi(cwd: &str) -> anyhow::Result<Vec<Account>> {
    // Left to finish on its own when it is given up on: dropped midway it would
    // leave its pi running, and its answer is kept for the next ask.
    let asked = tokio::spawn(crate::harness::pi::models::try_list());
    let (models, unread) = match tokio::time::timeout(PROBE_TIMEOUT, asked).await {
        Ok(Ok(Ok(models))) => (models, None),
        Ok(Ok(Err(err))) => (Vec::new(), Some(err)),
        Ok(Err(err)) => (Vec::new(), Some(err.into())),
        Err(_) => (Vec::new(), Some(anyhow::anyhow!("pi took too long to answer"))),
    };
    let served: Vec<String> = crate::harness::pi::models::by_provider(&models)
        .into_iter()
        .map(|(provider, _)| provider)
        .collect();
    let mut providers = served.clone();

    // A key this module wrote is a credential pi holds whether or not it serves
    // a model list yet, so the store is folded in — without it, pasting a key
    // and watching no row appear reads as the save having failed.
    for provider in pi_store_providers() {
        if !providers.contains(&provider) {
            providers.push(provider);
        }
    }

    let rows = futures_util::future::join_all(providers.into_iter().map(|provider| {
        let serves_models = served.contains(&provider);
        pi_provider(provider, serves_models, cwd)
    }))
    .await;
    // Without the list, only a login that checks out says anything: another may
    // sit in the environment or an extension, unseen.
    match unread {
        Some(err) if rows.iter().all(|row| row.state != AccountState::LoggedIn) => Err(err),
        _ => Ok(rows),
    }
}

async fn pi_provider(provider: String, serves_models: bool, cwd: &str) -> Account {
    let checked = pi_check(&provider, cwd).await;

    // `pi auth check` loads no extensions, so it answers `provider_not_found`
    // for every provider one registers, pi-claude-bridge's included, while the
    // model list (which does load them) serves it. Unknown, not signed in: an
    // extension may hand pi a placeholder key and keep the real login to itself
    // — the bridge's is Claude Code's, and it lists every model while that is
    // signed out. Its sign-in is the extension's, so nothing here offers one.
    if serves_models && checked.as_ref().is_some_and(PiCheck::is_unknown_provider) {
        return Account {
            label: pi_label(&provider),
            provider: Some(provider),
            state: AccountState::Unknown,
            auth_type: None,
            detail: Some("Signs in through its pi extension".to_string()),
            can_sign_out: false,
            can_change_method: false,
            signs_in_elsewhere: true,
        };
    }

    let (state, auth_type, detail) = match checked {
        Some(check) if check.status == "ready" => (
            AccountState::LoggedIn,
            check.auth_type.map(|kind| match kind.as_str() {
                "oauth" => "OAuth".to_string(),
                "api_key" | "apiKey" => "API key".to_string(),
                other => other.to_string(),
            }),
            None,
        ),
        Some(check) => (AccountState::LoggedOut, None, check.reason.map(humanize)),
        // The model list named it, so pi serves it; the check is what could not
        // be read. Unknown rather than signed out, since the stronger claim is
        // the one contradicted by the very list this name came from.
        None => (AccountState::Unknown, None, None),
    };

    Account {
        label: pi_label(&provider),
        // Signing out is removing pi's own record of it, which this module
        // wrote the other half of — so it is offered only where there is a
        // record to remove.
        can_sign_out: state == AccountState::LoggedIn && pi_store_providers().contains(&provider),
        can_change_method: auth_options(Harness::Pi, Some(&provider)).len() > 1,
        signs_in_elsewhere: false,
        provider: Some(provider),
        state,
        auth_type,
        detail,
    }
}

/// `pi auth check` for one provider, parsed.
///
/// `--no-refresh`, or reading the page silently renews the reader's OAuth token
/// as a side effect of looking at it. A stale credential should be reported as
/// stale; refreshing it is what the next turn is for.
async fn pi_check(provider: &str, cwd: &str) -> Option<PiCheck> {
    run(
        Harness::Pi,
        &["auth", "check", "--provider", provider, "--json", "--no-refresh"],
        cwd,
    )
    .await
    .ok()
    .and_then(|said| serde_json::from_str::<PiCheck>(&said.out).ok())
}

/// The shortlist's name for a provider, or its own id.
///
/// Falling through to the id is what keeps the shortlist from being an
/// authority: a provider pi serves that nobody here listed draws its own name
/// rather than going missing.
fn pi_label(provider: &str) -> String {
    pi_known(provider).map_or_else(|| provider.to_string(), |entry| entry.label.to_string())
}

/// `credentials_not_configured` → `Credentials not configured`.
///
/// pi answers in snake case, which reads as a log line rather than as a
/// sentence about the reader's own account.
fn humanize(reason: String) -> String {
    let spaced = reason.replace('_', " ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => spaced,
    }
}

#[derive(Deserialize)]
struct FxStatus {
    #[serde(default)]
    connected_providers: Vec<String>,
    /// Which one is actually serving, in fx's own words ("Grok subscription").
    #[serde(default)]
    auth: Option<String>,
}

/// fx, one row per provider, and the three are a closed set.
///
/// Unlike pi's, fx's providers *are* nameable — `fx login [vercel|codex|grok]`
/// is the whole list — so all three are drawn whether connected or not, which
/// is what makes signing into a new one reachable from the rows themselves.
async fn fx(cwd: &str) -> anyhow::Result<Vec<Account>> {
    let stdout = run(Harness::Fx, &["status", "--json"], cwd).await?.out;
    let status: FxStatus = serde_json::from_str(&stdout)
        .map_err(|err| anyhow::anyhow!("couldn't read what fx said about its providers: {err}"))?;

    Ok(FX_PROVIDERS
        .iter()
        .map(|(arg, wire, label)| {
            let connected = status.connected_providers.iter().any(|p| p == wire);

            Account {
                provider: Some(arg.to_string()),
                label: label.to_string(),
                state: if connected {
                    AccountState::LoggedIn
                } else {
                    AccountState::LoggedOut
                },
                // fx names one provider as the active one and says nothing
                // about the rest, so the sentence goes on the row it is about.
                detail: (connected && names(status.auth.as_deref(), label))
                    .then(|| status.auth.clone())
                    .flatten(),
                auth_type: None,
                can_sign_out: connected,
                can_change_method: auth_options(Harness::Fx, Some(arg)).len() > 1,
                signs_in_elsewhere: false,
            }
        })
        .collect())
}

/// Whether fx's `auth` sentence is about this provider.
///
/// Matched loosely on purpose: the field is prose ("Grok subscription", "Vercel
/// AI Gateway") and a miss costs one detail line where a wrong hit would put
/// another provider's plan under this one's name.
fn names(auth: Option<&str>, label: &str) -> bool {
    auth.is_some_and(|auth| auth.to_lowercase().contains(&label.to_lowercase()))
}

// ---------------------------------------------------------------- pi's store

/// Where pi keeps its credentials.
fn pi_auth_path() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join(".pi/agent/auth.json"))
}

/// Serializes Dray's own read-modify-write of pi's credential file.
///
/// The file is rewritten **whole**, so two of these interleaving loses whichever
/// read first — and the pair that can do it is ordinary: saving a key while a
/// sign-out is in flight. It cannot lock against *pi*, which is a second writer
/// with no lock to take; what it removes is this process racing itself.
static PI_STORE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// pi's credential file, or an empty map.
///
/// **For reading only.** A missing, unreadable or malformed file all read as no
/// credentials here, which is right for a caller listing what is there: the
/// worst case is a row saying a provider is not configured when it is, and the
/// probe next door answers the same question independently.
///
/// A *writer* must take [`pi_auth_strict`] instead, or an unreadable file would
/// be replaced by a map holding one entry.
fn pi_auth() -> Map<String, Value> {
    pi_auth_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|raw| serde_json::from_str::<Map<String, Value>>(&raw).ok())
        .unwrap_or_default()
}

/// pi's credential file for a caller about to rewrite it.
///
/// **A file that cannot be read or cannot be parsed is an error, never an empty
/// map**, and the difference is every other credential in it: the file is
/// rewritten whole, so treating a transient read failure or a malformed byte as
/// "no credentials" writes a file holding one entry and silently drops every
/// OAuth record `/login` put there. Only *absent* is empty, which is the
/// ordinary state of a machine that has never signed pi in.
///
/// Malformed is refused rather than recovered from — the opposite of
/// `settings::update`, and for the opposite reason: bytes that cannot be parsed
/// cannot be preserved, and what would be lost here is credentials rather than
/// preferences.
fn pi_auth_strict() -> Result<Map<String, Value>, String> {
    let path = pi_auth_path().ok_or("no home directory")?;
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(err) => return Err(format!("couldn't read pi's credentials: {err}")),
    };
    if raw.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(&raw).map_err(|err| {
        format!("pi's credential file isn't readable JSON ({err}), so Dray won't overwrite it.")
    })
}

/// Reads pi's store, lets `edit` change it, and puts it back — or changes
/// nothing at all.
///
/// One function because both writers need the same four guarantees: the lock
/// above, a strict read, `0600` on the *create*, and a rename rather than a
/// truncating write. `edit` answers `Err` to call the whole thing off, which is
/// what a sign-out for a provider pi does not hold does.
fn pi_edit_store(edit: impl FnOnce(&mut Map<String, Value>) -> Result<(), String>) -> Result<(), String> {
    let path = pi_auth_path().ok_or("no home directory")?;
    let dir = path.parent().ok_or("no pi directory")?.to_path_buf();

    // Held across the read, the edit and the rename — the whole point of it —
    // and nothing in here awaits, so it cannot be held across a suspend.
    let _guard = PI_STORE.lock().unwrap_or_else(|err| err.into_inner());

    let mut auth = pi_auth_strict()?;
    edit(&mut auth)?;
    let body = serde_json::to_string_pretty(&auth).map_err(|err| err.to_string())?;

    std::fs::create_dir_all(&dir).map_err(|err| format!("couldn't reach pi's directory: {err}"))?;
    crate::store::write_private_atomic(&path, body.as_bytes())
        .map_err(|err| format!("couldn't write pi's credentials: {err}"))?;

    // The model list is per provider, so a credential moving is a new list.
    crate::harness::pi::models::forget();
    Ok(())
}

/// Which providers pi holds a credential for, **names only**.
///
/// The tokens beside them are never read. This exists because a key written a
/// moment ago is a credential pi has before it is a model list pi serves.
fn pi_store_providers() -> Vec<String> {
    pi_auth().keys().cloned().collect()
}

/// The providers `harness` holds a credential for, by its own provider id, for
/// [`crate::cheap_model`] to pick a background model on. Read off the same
/// stores the Accounts rows are, never asking a model list, since a job runs
/// per message. Empty for any harness but pi and OpenCode.
pub(crate) async fn signed_in_providers(harness: Harness) -> Vec<String> {
    match harness {
        Harness::Pi => pi_store_providers(),
        Harness::OpenCode if binpath::opencode_v2().await => {
            let Ok(cwd) = crate::title::scratch_dir().await else { return Vec::new() };
            match opencode_integrations(&cwd.to_string_lossy()).await {
                Ok(all) => held_providers(opencode_rows(&all)),
                Err(err) => {
                    eprintln!("[cheap model] OpenCode's sign-ins: {err:#}");
                    Vec::new()
                }
            }
        }
        Harness::OpenCode => held_providers(opencode().await.unwrap_or_default()),
        _ => Vec::new(),
    }
}

fn held_providers(rows: Vec<Account>) -> Vec<String> {
    rows.into_iter()
        .filter(|row| row.state == AccountState::LoggedIn)
        .filter_map(|row| row.provider)
        .collect()
}

/// Writes one provider's API key into pi's own store, leaving the rest alone.
///
/// **Shape read out of pi's bundle, not out of a document pi published**:
/// a credential is `{"type": "api_key", "key": "…"}` under the provider's id,
/// beside the `{"type": "oauth", …}` entries `/login` writes. So it is checked
/// by `pi auth check` afterwards rather than trusted — if pi moves the shape,
/// the row says the credential is not configured instead of claiming a save
/// that did nothing.
///
/// Every other credential in the file is left exactly as it was — see
/// [`pi_edit_store`], which is where that promise is actually kept.
fn pi_write_key(provider: &str, key: &str) -> Result<(), String> {
    pi_edit_store(|auth| {
        auth.insert(
            provider.to_string(),
            serde_json::json!({ "type": "api_key", "key": key }),
        );
        Ok(())
    })
}

/// Removes one provider from pi's store, for a pi older than `pi auth logout`.
fn pi_forget_provider(provider: &str) -> Result<(), String> {
    pi_edit_store(|auth| {
        auth.remove(provider)
            .map(|_| ())
            .ok_or_else(|| format!("pi holds no credential for {provider}."))
    })
}

// -------------------------------------------------------------------- writes

/// Whether `provider` is one `fx logout` takes as an argument.
///
/// A closed set rather than an escaping rule, which is what makes handing the
/// name to a command line safe. pi's providers are deliberately **not** here:
/// its set is open, so a pi name is judged by [`plausible_provider`] instead.
fn login_provider(harness: Harness, provider: &str) -> bool {
    harness == Harness::Fx && FX_PROVIDERS.iter().any(|(arg, _, _)| *arg == provider)
}

/// Whether a name is one this build will hand to a CLI.
///
/// Belt and braces beside the closed-set checks: everything below reaches a
/// process argument or a shell script, and a provider typed by the reader —
/// which pi's is — has to be judged on shape before pi is asked about it.
fn plausible_provider(provider: &str) -> bool {
    !provider.is_empty()
        && provider.len() <= 64
        && provider
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Saves a pasted key into the CLI's own store.
///
/// **Only the key routes reach Rust at all.** Every other option is a command
/// the reader runs themselves — see [`AuthOption::command`] — so there is no
/// terminal path here and no shell string composed anywhere for this flow.
///
/// Every argument is judged against what [`auth_options`] offered rather than
/// taken as given: `auth` must be an id that list holds *for this provider*,
/// which is what stops a key field being honoured on `openai-codex`, whose only
/// way in is OAuth.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn add_agent_account(
    harness: Harness,
    provider: Option<String>,
    auth: String,
    key: Option<String>,
) -> Result<(), String> {
    let provider = provider.filter(|p| !p.is_empty());
    if let Some(provider) = provider.as_deref() {
        if !plausible_provider(provider) {
            return Err(format!("{provider} is not a provider name."));
        }
    }

    let option = installed_options(harness, provider.as_deref(), headless())
        .await
        .into_iter()
        .find(|option| option.id == auth)
        .ok_or_else(|| format!("{} has no such way of signing in.", harness.label()))?;

    if !option.needs_key {
        return Err("That one is run in a terminal.".to_string());
    }

    // Refused before anything is spawned or written: an empty key handed to
    // `codex login --with-api-key` comes back as its usage text, which reads as
    // Dray malfunctioning rather than as an empty field.
    let key = key.unwrap_or_default().trim().to_string();
    if key.is_empty() {
        return Err("Paste a key first.".to_string());
    }

    match harness {
        Harness::ClaudeCode => claude_set_key(&key).await,
        Harness::Codex => codex_set_key(&key).await,
        Harness::Pi => {
            let provider = provider.ok_or("Pick a provider first.")?;
            // Asked of pi rather than of the shortlist, which is why a provider
            // added after this build still works and a typo is still refused.
            //
            // No cwd, unlike the probes: the only thing read out of this is
            // whether pi knows the *name*, which no project directory can move,
            // and the store this is about to write is under `$HOME`.
            match pi_check(&provider, "").await {
                Some(check) if check.status == "not_ready" && check.reason.as_deref() == Some("provider_not_found") => {
                    return Err(format!("pi doesn't know a provider called {provider}."))
                }
                // A probe that could not run is not proof of a bad name, and
                // refusing here would block a save over a failure that has
                // nothing to do with what was typed.
                _ => {}
            }
            pi_write_key(&provider, &key)
        }
        Harness::OpenCode => {
            let provider = provider.ok_or("Pick a provider first.")?;
            opencode_set_key(&provider, &key).await?;
            crate::harness::opencode::models::forget();
            Ok(())
        }
        Harness::Omp => {
            let provider = provider.ok_or("Name the provider first.")?;
            crate::harness::omp::accounts::set_key(&provider, &key).await.map_err(|err| format!("{err:#}"))?;
            // The first key is what makes omp mint its keyring master key, and a
            // Cloud machine's keyring is gone on its next boot unless carried.
            #[cfg(target_os = "linux")]
            if let Ok(home) = crate::store::get_home_app_dir().await {
                crate::cloud_machine::keep_keyring(&home).await;
            }
            Ok(())
        }
        _ => Err(format!("{} cannot take a key here.", harness.label())),
    }
}

/// The Vault name a Claude API key is saved under.
const CLAUDE_KEY_SECRET: &str = "ANTHROPIC_API_KEY";

/// Saves a Claude API key to Dray's Vault and points Claude's own
/// `apiKeyHelper` at it, which `claude auth status` then reports as
/// `api_key_helper`. Claude has no command that stores a key, and the helper
/// is the setting it documents for one; it outranks a subscription sign-in.
async fn claude_set_key(key: &str) -> Result<(), String> {
    let path = crate::secrets::save_for_agent(CLAUDE_KEY_SECRET, key)
        .await
        .map_err(|err| format!("couldn't save the key: {err:#}"))?;
    let helper = claude_key_helper(&path).ok_or("Dray's Vault is in a folder Claude can't be pointed at.")?;
    claude_edit_settings(|settings| {
        settings.insert("apiKeyHelper".to_string(), Value::String(helper));
        true
    })
}

/// The helper command that prints the key from `path`, or none where the path
/// can't be quoted for a shell.
fn claude_key_helper(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    (!path.contains('\'')).then(|| format!("cat '{path}'"))
}

/// Whether Claude's `apiKeyHelper` is the one [`claude_set_key`] wrote for
/// `path`.
pub fn key_helper_reads(path: &Path) -> bool {
    let Some(helper) = claude_key_helper(path) else { return false };
    let Some(settings) = claude_settings_path().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return false;
    };
    serde_json::from_str::<Value>(&settings)
        .ok()
        .and_then(|s| s.get("apiKeyHelper").and_then(Value::as_str).map(|h| h == helper))
        .unwrap_or(false)
}

/// Points Claude's `apiKeyHelper` at the key's new file, where it names the
/// old one: the vault (#1876) moved agent keys out of the folder it seals.
/// A helper the reader wrote, or none, is left alone.
pub fn repoint_key_helper(old: &Path, new: &Path) -> Result<(), String> {
    let (Some(old), Some(new)) = (claude_key_helper(old), claude_key_helper(new)) else {
        return Err("a path a shell can't quote".to_string());
    };
    claude_edit_settings(|settings| match settings.get("apiKeyHelper") {
        Some(Value::String(helper)) if *helper == old => {
            settings.insert("apiKeyHelper".to_string(), Value::String(new));
            true
        }
        _ => false,
    })
}

/// Whether `helper` is one [`claude_set_key`] wrote, so a sign-out removes
/// Dray's and leaves the reader's own alone.
fn is_dray_key_helper(helper: &str) -> bool {
    helper.starts_with("cat '") && helper.ends_with(&format!("{CLAUDE_KEY_SECRET}'"))
}

/// Claude's user settings file, where `CLAUDE_CONFIG_DIR` says or `~/.claude`.
pub(crate) fn claude_settings_path() -> Option<PathBuf> {
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".claude")))?;
    Some(dir.join("settings.json"))
}

/// Edits Claude's `settings.json` in place, keeping every other key. A file
/// that isn't a JSON object is refused rather than replaced. `edit` answers
/// whether it changed anything; nothing is written where it didn't.
fn claude_edit_settings(edit: impl FnOnce(&mut Map<String, Value>) -> bool) -> Result<(), String> {
    let path = claude_settings_path().ok_or("no home directory")?;
    let mut settings = match std::fs::read_to_string(&path) {
        Ok(raw) if raw.trim().is_empty() => Map::new(),
        Ok(raw) => match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => map,
            _ => return Err(format!("{} isn't JSON Dray can edit; left it as it was.", path.display())),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(err) => return Err(format!("couldn't read Claude's settings: {err}")),
    };
    if !edit(&mut settings) {
        return Ok(());
    }
    let body = serde_json::to_string_pretty(&settings).map_err(|err| err.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|err| format!("couldn't reach Claude's settings: {err}"))?;
    }
    crate::store::write_private_atomic(&path, body.as_bytes())
        .map_err(|err| format!("couldn't write Claude's settings: {err}"))
}

/// Hands a key to Codex's own store.
///
/// `codex login --with-api-key` reads it off **stdin**, so nothing is written
/// by Dray and nothing is kept. It also **flips `auth_mode`**, which is why the
/// option carrying it says out loud that it replaces the ChatGPT sign-in — the
/// switch is the CLI's, but the sentence has to be ours, since `codex` says
/// nothing before doing it.
async fn codex_set_key(key: &str) -> Result<(), String> {
    let bin = binpath::agent_binary(Harness::Codex).await;
    let mut child = binpath::command(&bin)
        .args(["login", "--with-api-key"])
        .env("PATH", agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Bounded below, and this is what makes the bound real: a timeout drops
        // the future, and without it the child lives on holding the key it was
        // handed.
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| format!("couldn't run codex: {err}"))?;

    {
        let mut stdin = child.stdin.take().ok_or("couldn't reach codex's stdin")?;
        stdin
            .write_all(key.as_bytes())
            .await
            .map_err(|err| format!("couldn't hand codex the key: {err}"))?;
        // Dropped here, closing the pipe: `--with-api-key` reads to EOF, so a
        // stdin left open holds the child forever.
    }

    let output = tokio::time::timeout(PROBE_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| "codex took too long to take the key.".to_string())?
        .map_err(|err| format!("codex didn't finish: {err}"))?;

    Said::from(output).or_refused("Codex refused the key.".to_string())
}

/// One entry of `~/.grok/auth.json`, keyed by its issuer.
///
/// Every other field is deliberately unread, and two of them are why: the record
/// holds `key` and `refresh_token`, which are the credential itself. Naming only
/// what the row draws is what keeps them out of this process.
#[derive(Deserialize)]
struct GrokCredential {
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    first_name: Option<String>,
    /// `oidc` for the browser and device flows alike.
    #[serde(default)]
    auth_mode: Option<String>,
}

/// OpenCode 1's providers, read off its credential file rather than asked: one
/// row per provider it holds a credential for, never the credential itself.
/// A key OpenCode takes from the environment is not listed.
///
/// **OpenCode 2 never writes that file**: it copies it into its own database
/// once and keeps every later sign-in there, so [`one`] asks 2 instead.
async fn opencode() -> anyhow::Result<Vec<Account>> {
    let data = match std::env::var_os("XDG_DATA_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => std::path::PathBuf::from(dir),
        None => std::env::home_dir()
            .ok_or_else(|| anyhow::anyhow!("no home directory to look for OpenCode's data in"))?
            .join(".local/share"),
    };
    let raw = match tokio::fs::read_to_string(data.join("opencode/auth.json")).await {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::from("{}"),
        Err(err) => return Err(err.into()),
    };
    let held: HashMap<String, serde_json::Value> =
        serde_json::from_str(&raw).map_err(|err| anyhow::anyhow!("couldn't read OpenCode's credential file: {err}"))?;

    if held.is_empty() {
        return Ok(own_keys(vec![Account {
            provider: None,
            label: "OpenCode".to_string(),
            state: if holds_api_key(std::env::vars_os()) { AccountState::Unknown } else { AccountState::LoggedOut },
            detail: None,
            auth_type: None,
            can_sign_out: false,
            can_change_method: false,
            signs_in_elsewhere: false,
        }])
        .await);
    }
    let mut rows: Vec<Account> = held
        .into_iter()
        .map(|(provider, credential)| Account {
            label: provider.clone(),
            provider: Some(provider),
            state: AccountState::LoggedIn,
            detail: None,
            auth_type: Some(match credential.get("type").and_then(|t| t.as_str()) {
                Some("api") => "API key".to_string(),
                Some("oauth") => "OAuth".to_string(),
                Some(other) => other.to_string(),
                None => "Credential".to_string(),
            }),
            can_sign_out: false,
            can_change_method: false,
            signs_in_elsewhere: false,
        })
        .collect();
    rows.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(rows)
}

/// Whether the environment holds an API key of any provider, which OpenCode 1
/// would run on and never list.
fn holds_api_key(vars: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>) -> bool {
    let mut vars = vars;
    vars.any(|(name, value)| !value.is_empty() && name.to_string_lossy().ends_with("_API_KEY"))
}

/// `rows`, with a login unread rather than signed out where the reader's config
/// gives a provider its own key: OpenCode runs on that and lists no credential.
async fn own_keys(rows: Vec<Account>) -> Vec<Account> {
    if rows.iter().any(|row| row.state != AccountState::LoggedOut) {
        return rows;
    }
    let config = crate::cheap_model::opencode_config().await;
    unread_where_keyed(rows, &config)
}

fn unread_where_keyed(mut rows: Vec<Account>, config: &serde_json::Map<String, Value>) -> Vec<Account> {
    if !crate::cheap_model::keyed_providers(config).is_empty() {
        for row in rows.iter_mut().filter(|row| row.provider.is_none()) {
            row.state = AccountState::Unknown;
        }
    }
    rows
}

/// One provider OpenCode 2 can sign into: how, and what it holds.
#[derive(Debug, Deserialize)]
struct Integration {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    methods: Vec<IntegrationMethod>,
    #[serde(default)]
    connections: Vec<Connection>,
}

#[derive(Debug, Deserialize)]
struct IntegrationMethod {
    /// `key`, `oauth`, `external` or `env`. Only `oauth` and `external` carry
    /// an `id`, which is what `--method` takes.
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    label: Option<String>,
    /// Questions asked alongside the key or sign-in — Azure's resource name.
    #[serde(default)]
    form: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct Connection {
    /// `credential` for one OpenCode stores, which alone can be signed out.
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: String,
    /// `key` or `oauth`.
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    status: Option<ConnectionStatus>,
}

#[derive(Debug, Deserialize)]
struct ConnectionStatus {
    #[serde(default)]
    status: String,
    #[serde(default)]
    message: Option<String>,
}

/// How many times OpenCode is asked while it lists nothing.
const OPENCODE_ASKS: usize = 5;

/// `opencode api GET /api/integration`: every provider, its ways in and the
/// credentials it holds, named and never carrying a secret.
///
/// **An empty list is no answer** (v2.6.7): its background server says that for
/// the first moment after it starts, so a good login would read as signed out.
async fn opencode_integrations(cwd: &str) -> anyhow::Result<Vec<Integration>> {
    #[derive(Deserialize)]
    struct Body {
        data: Vec<Integration>,
    }
    for _ in 0..OPENCODE_ASKS {
        let said = run(Harness::OpenCode, &["api", "GET", "/api/integration"], cwd).await?;
        if !said.ok {
            anyhow::bail!("OpenCode couldn't list its providers: {}", if said.err.is_empty() { said.out } else { said.err });
        }
        let all = serde_json::from_str::<Body>(&said.out)
            .map_err(|err| anyhow::anyhow!("couldn't read OpenCode's providers: {err}"))?
            .data;
        if !all.is_empty() {
            return Ok(all);
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    anyhow::bail!("OpenCode is still starting")
}

/// A row per provider holding a credential. One OpenCode says needs signing in
/// again — "Reconnect OpenCode Console to continue" — reads as signed out with
/// its sentence, rather than as the working login a stored credential implies.
fn opencode_rows(integrations: &[Integration]) -> Vec<Account> {
    let rows: Vec<Account> = integrations
        .iter()
        .filter_map(|integration| {
            let held = integration.connections.first()?;
            let lapsed = held.status.as_ref().filter(|s| s.status == "needs_auth");
            Some(Account {
                provider: Some(integration.id.clone()),
                label: if integration.name.is_empty() { integration.id.clone() } else { integration.name.clone() },
                state: if lapsed.is_some() { AccountState::LoggedOut } else { AccountState::LoggedIn },
                detail: lapsed.and_then(|s| s.message.clone()),
                auth_type: Some(match (held.kind.as_str(), held.method.as_deref()) {
                    ("credential", Some("key")) => "API key".to_string(),
                    ("credential", Some("oauth")) => "OAuth".to_string(),
                    ("credential", _) => "Credential".to_string(),
                    _ => "Environment".to_string(),
                }),
                can_sign_out: integration.connections.iter().any(|c| c.kind == "credential"),
                can_change_method: opencode_options(integration).len() > 1,
                signs_in_elsewhere: false,
            })
        })
        .collect();
    if rows.is_empty() {
        return vec![Account {
            provider: None,
            label: "OpenCode".to_string(),
            state: AccountState::LoggedOut,
            detail: None,
            auth_type: None,
            can_sign_out: false,
            can_change_method: false,
            signs_in_elsewhere: false,
        }];
    }
    rows
}

/// What the Add-account flow offers on OpenCode 2: every provider with a way in
/// Dray can start. A provider read from the environment alone has none.
fn opencode_providers(integrations: &[Integration]) -> Vec<ProviderChoice> {
    integrations
        .iter()
        .filter(|integration| plausible_provider(&integration.id) && !opencode_options(integration).is_empty())
        .map(|integration| ProviderChoice {
            id: integration.id.clone(),
            label: if integration.name.is_empty() { integration.id.clone() } else { integration.name.clone() },
        })
        .collect()
}

/// One OpenCode 2 provider's ways in. A plain key is pasted here and handed to
/// OpenCode's server; a sign-in, or a key that comes with questions, runs
/// `opencode auth login <provider> --method <id>` in a terminal.
fn opencode_options(integration: &Integration) -> Vec<AuthOption> {
    let provider = &integration.id;
    if !plausible_provider(provider) {
        return Vec::new();
    }
    integration
        .methods
        .iter()
        .filter_map(|method| {
            let asks = method.form.iter().any(|field| field.get("required").and_then(Value::as_bool) == Some(true));
            let (id, label, command) = match (method.kind.as_str(), method.id.as_deref()) {
                ("key", _) if !asks => ("key".to_string(), "API key".to_string(), None),
                ("key", _) => ("key".to_string(), "API key".to_string(), Some(format!("opencode auth login {provider}"))),
                ("oauth" | "external", Some(id)) if plausible_provider(id) => (
                    id.to_string(),
                    "Sign in".to_string(),
                    Some(format!("opencode auth login {provider} --method {id}")),
                ),
                _ => return None,
            };
            Some(AuthOption {
                id,
                label: method.label.clone().unwrap_or(label),
                needs_key: command.is_none(),
                command,
                hint: asks.then(|| "OpenCode asks for the rest in the terminal.".to_string()),
            })
        })
        .collect()
}

/// Hands a key to OpenCode 2's own store, through its background server.
///
/// Its CLI takes a key only at a prompt, and `opencode api` only on the command
/// line, where any process here could read it. The server's own route takes
/// it in a request body instead, authenticated with the password it leaves in
/// `service.json` beside its address. `opencode api GET /api/info` first, which
/// starts the server where it is not running.
async fn opencode_set_key(provider: &str, key: &str) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Service {
        url: String,
        password: String,
    }
    run(Harness::OpenCode, &["api", "GET", "/api/info"], "")
        .await
        .map_err(|err| format!("{err:#}"))?;
    // ponytail: the XDG layout OpenCode 2 uses on macOS and Linux; Windows
    // keeps it elsewhere and gets the terminal's sign-in until measured.
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".local/state")))
        .ok_or("no home directory to find OpenCode's server in")?;
    let raw = tokio::fs::read_to_string(state.join("opencode/service.json"))
        .await
        .map_err(|err| format!("couldn't find OpenCode's server: {err}"))?;
    let service: Service = serde_json::from_str(&raw).map_err(|err| format!("couldn't read OpenCode's server file: {err}"))?;

    let response = crate::http()
        .post(format!("{}/api/integration/{provider}/connect/key", service.url.trim_end_matches('/')))
        .basic_auth("opencode", Some(&service.password))
        .json(&serde_json::json!({ "key": key }))
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .map_err(|err| format!("couldn't reach OpenCode's server: {err}"))?;
    if response.status().is_success() {
        return Ok(());
    }
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let said = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string));
    Err(said.unwrap_or_else(|| format!("OpenCode refused the key ({status})")))
}

/// Signs every stored credential of one provider out of OpenCode 2. `opencode
/// auth logout <provider> <credential>` asks nothing once both are named.
async fn opencode_sign_out(provider: &str) -> Result<(), String> {
    let integrations = opencode_integrations("").await.map_err(|err| format!("{err:#}"))?;
    let held: Vec<&str> = integrations
        .iter()
        .filter(|integration| integration.id == provider)
        .flat_map(|integration| &integration.connections)
        .filter(|connection| connection.kind == "credential" && !connection.id.is_empty())
        .map(|connection| connection.id.as_str())
        .collect();
    if held.is_empty() {
        return Err(format!("OpenCode holds no sign-in for {provider}."));
    }
    for credential in held {
        run(Harness::OpenCode, &["auth", "logout", provider, credential], "")
            .await
            .map_err(|err| format!("{err:#}"))?
            .or_refused("OpenCode refused the sign-out.".to_string())?;
    }
    Ok(())
}

/// grok, read off its own credential file rather than asked.
///
/// **There is no `grok auth status`**, and the two routes that could answer both
/// end at this file: `grok models` prints "You are logged in with grok.com" and
/// nothing else, and the ACP handshake's `authMethods` carries a `cached_token`
/// entry whose own description reads "Cached token from ~/.grok/auth.json". Both
/// cost a child for a subset of what the file holds — and only the file names
/// *who* is signed in, which is the question this tab exists to answer.
///
/// `GROK_HOME` is honoured for the same reason the probes next door run in the
/// session's own directory: a CLI resolves its config against the environment it
/// is started in, and a read that ignores it answers for a different install.
///
/// No file means signed out, and that is exact here rather than cautious:
/// `session/new` refuses with `-32000 Authentication required` and **writes
/// nothing to stderr**, so a Dray session simply could not start.
async fn grok() -> anyhow::Result<Vec<Account>> {
    let home = match std::env::var_os("GROK_HOME").filter(|home| !home.is_empty()) {
        Some(home) => std::path::PathBuf::from(home),
        None => std::env::home_dir()
            .ok_or_else(|| anyhow::anyhow!("no home directory to look for ~/.grok in"))?
            .join(".grok"),
    };

    let raw = tokio::fs::read_to_string(home.join("auth.json")).await;
    // An unreadable file is **not** signed out: it may be perfectly good and
    // merely unreachable for a moment, and telling a reader to sign in again
    // over a permissions blip sends them to replace a credential that works.
    let credential: Option<GrokCredential> = match raw {
        Ok(raw) => serde_json::from_str::<HashMap<String, GrokCredential>>(&raw)
            .map_err(|err| anyhow::anyhow!("couldn't read grok's credential file: {err}"))?
            .into_values()
            .next(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };

    // An API key is grok's other route and it lives in the reader's own
    // environment, so there is nothing on disk to read and nothing for Dray to
    // save. Reported because a machine running on one is signed in and a row
    // saying otherwise would send the reader to fix nothing.
    let api_key = std::env::var_os("XAI_API_KEY").is_some_and(|key| !key.is_empty());

    let Some(credential) = credential else {
        return Ok(vec![Account {
            provider: None,
            label: "xAI".to_string(),
            state: if api_key {
                AccountState::LoggedIn
            } else {
                AccountState::LoggedOut
            },
            detail: api_key.then(|| "XAI_API_KEY in this environment".to_string()),
            auth_type: api_key.then(|| "API key".to_string()),
            // `grok logout` has nothing to drop, and unsetting somebody's
            // environment variable is not Dray's to do.
            can_sign_out: false,
            can_change_method: auth_options(Harness::Grok, None).len() > 1,
            signs_in_elsewhere: false,
        }]);
    };

    // Email first, then the name — the reader asking this is nearly always
    // checking they are not on the other account.
    let detail = [credential.email, credential.first_name]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

    Ok(vec![Account {
        provider: None,
        label: "xAI".to_string(),
        state: AccountState::LoggedIn,
        detail: (!detail.is_empty()).then_some(detail),
        auth_type: Some(match credential.auth_mode.as_deref() {
            // grok's own spelling for both of its browser flows.
            Some("oidc") | Some("Oidc") => "Grok account".to_string(),
            Some(other) => other.to_string(),
            None => "Grok account".to_string(),
        }),
        can_sign_out: true,
        can_change_method: auth_options(Harness::Grok, None).len() > 1,
        signs_in_elsewhere: false,
    }])
}

/// agy's Google sign-in. Where it can, agy keeps it in the OS keyring
/// (go-keyring: Windows' Credential Manager, a Mac's Keychain), which Dray
/// cannot read; where there is none it writes
/// `~/.gemini/antigravity-cli/antigravity-oauth-token`, whose `id_token_email`
/// names the account (measured on 1.5.26 on Linux). So the file first, and
/// with none `agy login --status`, which reads either (1.5.31: exit 0 and
/// "Signed in as <email>." when signed in) — without it a Windows sign-in
/// never read as done (#2185). A Gemini API key or ADC sign-in lives in the
/// reader's environment and settings, which this does not read.
async fn antigravity(cwd: &str) -> anyhow::Result<Vec<Account>> {
    #[derive(serde::Deserialize)]
    struct Token {
        #[serde(default)]
        id_token_email: Option<String>,
        #[serde(default)]
        auth_method: Option<String>,
    }
    let path = std::env::home_dir()
        .ok_or_else(|| anyhow::anyhow!("no home directory to look for ~/.gemini in"))?
        .join(".gemini/antigravity-cli/antigravity-oauth-token");
    let token: Option<Token> = match tokio::fs::read_to_string(&path).await {
        Ok(raw) => Some(serde_json::from_str(&raw).map_err(|err| anyhow::anyhow!("couldn't read agy's sign-in: {err}"))?),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    let mut unread = false;
    let (signed_in, detail) = match &token {
        Some(token) => (true, token.id_token_email.clone()),
        None => {
            let said = look(Harness::Antigravity, &["login", "--status"], cwd).await?;
            unread = said.keyring_locked && !said.ok;
            let said_who = said.ok.then(|| agy_signed_in_as(&said.out)).flatten();
            (said.ok, if unread { Some(KEYRING_LOCKED.to_string()) } else { said_who })
        }
    };
    Ok(vec![Account {
        provider: None,
        label: "Google".to_string(),
        state: if signed_in {
            AccountState::LoggedIn
        } else if unread {
            AccountState::Unknown
        } else {
            AccountState::LoggedOut
        },
        detail,
        auth_type: token.and_then(|t| match t.auth_method.as_deref() {
            Some("consumer") => Some("Google account".to_string()),
            Some(other) if !other.is_empty() => Some(other.to_string()),
            _ => None,
        }),
        can_sign_out: false,
        can_change_method: false,
        signs_in_elsewhere: false,
    }])
}

/// The account in `agy login --status`'s "Signed in as <email>." or
/// "Signed in as <email> (<project>).", as its strings spell them.
fn agy_signed_in_as(said: &str) -> Option<String> {
    let rest = said.split_once("Signed in as ")?.1;
    let who = rest.split([' ', '\n', '\r']).next()?.trim_end_matches('.');
    (!who.is_empty()).then(|| who.to_string())
}

/// Signs one credential out, where the CLI can do it without a terminal.
///
/// All five can: `claude auth logout`, `codex logout` and `grok logout` drop
/// the one credential each holds, `fx logout <provider>` drops one of three,
/// and `pi auth logout <provider>` one of pi's. pi's removes only what pi
/// stored, never an environment variable, which is why a pi row offers it only
/// where the store holds the provider.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn sign_out_agent(harness: Harness, provider: Option<String>) -> Result<(), String> {
    let provider = provider.filter(|p| !p.is_empty());

    if harness == Harness::ClaudeCode {
        // `claude auth logout` leaves `apiKeyHelper` in place, so a key Dray
        // pointed Claude at is taken away first; the logout then drops any
        // subscription login under it, and succeeds with none (2.1.339).
        claude_edit_settings(|settings| {
            settings.get("apiKeyHelper").and_then(Value::as_str).is_some_and(is_dray_key_helper)
                && settings.remove("apiKeyHelper").is_some()
        })?;
    }

    let args: Vec<&str> = match harness {
        Harness::ClaudeCode => vec!["auth", "logout"],
        Harness::Codex => vec!["logout"],
        Harness::Grok => vec!["logout"],
        Harness::Fx => {
            let provider = provider.as_deref().ok_or("Which provider?")?;
            if !login_provider(harness, provider) {
                return Err(format!("{provider} is not an fx provider."));
            }
            vec!["logout", provider]
        }
        Harness::Pi => {
            let provider = provider.as_deref().ok_or("Which provider?")?;
            if !plausible_provider(provider) {
                return Err(format!("{provider} is not a provider name."));
            }
            if !pi_shell_auth().await {
                return pi_forget_provider(provider);
            }
            vec!["auth", "logout", provider]
        }
        // OpenCode 2 names each credential, so it signs out without asking.
        // 1's is unmeasured and not offered: `can_sign_out` is false on its rows.
        Harness::OpenCode if binpath::opencode_v2().await => {
            let provider = provider.as_deref().ok_or("Which provider?")?;
            if !plausible_provider(provider) {
                return Err(format!("{provider} is not a provider name."));
            }
            opencode_sign_out(provider).await?;
            crate::harness::opencode::models::forget();
            return Ok(());
        }
        Harness::OpenCode => return Err("Sign out in a terminal: opencode auth logout".to_string()),
        // Over omp's RPC, since its store is an encrypted database.
        Harness::Omp => {
            let provider = provider.as_deref().ok_or("Which provider?")?;
            if !plausible_provider(provider) {
                return Err(format!("{provider} is not a provider name."));
            }
            return crate::harness::omp::accounts::sign_out(provider).await.map_err(|err| format!("{err:#}"));
        }
        // `/logout` lives inside agy's own TUI alone; `can_sign_out` is false.
        Harness::Antigravity => return Err("Sign out in a terminal: run agy and type /logout".to_string()),
        Harness::Acp(_) => return Err("Sign out with the agent's own CLI.".to_string()),
        Harness::Other(_) => return Err("Dray cannot drive that agent.".to_string()),
    };

    // Bounded like the probes: a CLI that decides to prompt instead of
    // answering would otherwise hold the page busy for the life of the app,
    // with Refresh and every row's menu disabled behind it.
    run(harness, &args, "")
        .await
        .map_err(|err| format!("{err:#}"))?
        .or_refused(format!("{} refused the sign-out.", harness.label()))?;
    if harness == Harness::Pi {
        // The model list is per provider, as in `pi_edit_store`.
        crate::harness::pi::models::forget();
    }
    Ok(())
}

// ------------------------------------------------------------------ commands

/// The ways into one harness, for the Add-account flow's second step.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn agent_auth_options(harness: Harness, provider: Option<String>) -> Vec<AuthOption> {
    installed_options(harness, provider.as_deref(), headless()).await
}

/// The ways in a sign-in dialog offers, outside the Agents page: the agent's
/// own login first, then the key routes `add_agent_account` and the sandbox
/// take. `providers` is who a key can be for, where the agent asks.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SignInChoices {
    pub options: Vec<AuthOption>,
    pub providers: Vec<ProviderChoice>,
}

/// [`SignInChoices`] for `harness`, labels taken from [`options`] so the
/// dialogs and the Agents page name each way in alike. Empty where the
/// agent's own login is the only way in.
pub fn sign_in_choices(harness: Harness) -> SignInChoices {
    let login = |id: &str, label: &str| AuthOption {
        id: id.to_string(),
        label: label.to_string(),
        needs_key: false,
        command: None,
        hint: None,
    };
    let keys = |all: Vec<AuthOption>| all.into_iter().filter(|o| o.needs_key).map(|o| AuthOption { hint: None, ..o });
    match harness {
        Harness::ClaudeCode | Harness::Codex => {
            let all = options(harness, None, true);
            let Some(first) = all.iter().find(|o| !o.needs_key) else { return SignInChoices::default() };
            let mut offered = vec![login(&first.id, &first.label)];
            offered.extend(keys(all));
            SignInChoices { options: offered, providers: Vec::new() }
        }
        Harness::Pi => SignInChoices {
            options: vec![login("oauth", "Sign in"), AuthOption { needs_key: true, ..login("api_key", "API key") }],
            providers: PI_PROVIDERS
                .iter()
                .filter(|p| p.api_key)
                .map(|p| ProviderChoice { id: p.id.to_string(), label: p.label.to_string() })
                .collect(),
        },
        // omp names its providers only once one is signed in, so a key is for
        // one of the usual few, by omp's own ids.
        Harness::Omp => SignInChoices {
            options: vec![login("oauth", "Sign in"), AuthOption { needs_key: true, ..login("api_key", "API key") }],
            providers: [
                ("anthropic", "Anthropic"),
                ("openai", "OpenAI"),
                ("google", "Google"),
                ("xai", "xAI"),
                ("openrouter", "OpenRouter"),
                ("vercel-ai-gateway", "Vercel AI Gateway"),
                ("zai", "Z.AI"),
            ]
            .into_iter()
            .map(|(id, label)| ProviderChoice { id: id.to_string(), label: label.to_string() })
            .collect(),
        },
        _ => SignInChoices::default(),
    }
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn agent_sign_in_choices(harness: Harness) -> SignInChoices {
    sign_in_choices(harness)
}

/// [`options`], with pi's sign-in moved back into its TUI where the pi
/// installed here predates `pi auth login`, and OpenCode 2's ways in read off
/// the provider itself.
async fn installed_options(harness: Harness, provider: Option<&str>, headless: bool) -> Vec<AuthOption> {
    if harness == Harness::OpenCode && binpath::opencode_v2().await {
        let Some(provider) = provider else {
            return Vec::new();
        };
        return opencode_integrations("")
            .await
            .unwrap_or_default()
            .iter()
            .find(|integration| integration.id == provider)
            .map(opencode_options)
            .unwrap_or_default();
    }
    let mut offered = options(harness, provider, headless);
    if harness == Harness::Pi && !pi_shell_auth().await {
        for option in offered.iter_mut().filter(|option| option.id == "oauth") {
            option.command = Some("pi".to_string());
            option.hint = Some(PI_TUI_HINT.to_string());
        }
    }
    offered
}

/// The first pi with `pi auth login` and `pi auth logout`.
const PI_SHELL_AUTH: (u64, u64, u64) = (1, 5, 1);

/// Whether the pi here has `pi auth login` and `pi auth logout`.
///
/// Read off `--version` rather than tried, so an old pi is never handed
/// `auth logout` to make sense of. An unreadable version takes the old road,
/// which works on every pi. Only yes
/// is remembered, since an update adds the commands and never takes them away.
async fn pi_shell_auth() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static HAS: AtomicBool = AtomicBool::new(false);
    if HAS.load(Ordering::Relaxed) {
        return true;
    }
    let has = run(Harness::Pi, &["--version"], "")
        .await
        .ok()
        .and_then(|said| crate::agent_updates::version_in(&said.out))
        .and_then(|version| crate::agent_updates::parse(&version))
        .is_some_and(|version| version >= PI_SHELL_AUTH);
    HAS.store(has, Ordering::Relaxed);
    has
}

/// Runs an interactive sign-in in a terminal.
///
/// **No shell string crosses the bridge.** The caller names the same closed set
/// `add_agent_account` takes — harness, provider, option id — and the command
/// is looked up here in [`auth_options`], which builds every one of them.
/// A frontend can therefore ask for a flow this build offered and nothing else,
/// which is the rule `permissions.rs` states and the reason this is not simply
/// handed the string the row is already showing.
///
/// Terminal.app rather than the terminal picked next door: handed a `.command`
/// file, it is the only one measured to run it. That pick still stands for
/// *opening a directory*, which is all the table behind it promises.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn run_agent_login(
    harness: Harness,
    provider: Option<String>,
    auth: String,
    cwd: String,
) -> Result<(), String> {
    let provider = checked_provider(provider)?;
    let offered = installed_options(harness, provider.as_deref(), false).await;
    let command = match pick(offered, harness, &auth) {
        Ok(command) => command,
        // OpenCode 2 lists its ways in per provider; with none named, its own
        // picker asks, which is what onboarding wants.
        Err(_) if harness == Harness::OpenCode && provider.is_none() && auth == "oauth" => "opencode auth login".into(),
        Err(err) => return Err(err),
    };
    // Every command starts with the agent's own name. The copy Dray runs takes
    // its place, not the reader's `PATH`'s: with OpenCode 1 and 2 both
    // installed, the bare name signed the other one in.
    let args = command.split_once(' ').map_or("", |(_, rest)| rest);
    let bin = binpath::agent_binary(harness).await;
    crate::apps::run_agent_in_terminal(&bin, args, &cwd).await
}

/// Resolve a method from Settings or the composer's default when no method was selected.
///
/// For a server, which is why `headless` is the caller's: this runs on the Mac
/// and answers for the machine at the other end of SSH. It cannot ask which pi
/// is installed there either, so it names the current one, which `dray setup`
/// installs.
pub fn login_command(harness: Harness, provider: Option<String>, auth: Option<&str>, headless: bool) -> Result<String, String> {
    let Some(auth) = auth else {
        return Ok(default_login_command(harness, headless).to_string());
    };
    let provider = checked_provider(provider)?;
    pick(options(harness, provider.as_deref(), headless), harness, auth)
}

/// A provider fit for a command line, or none.
fn checked_provider(provider: Option<String>) -> Result<Option<String>, String> {
    match provider.filter(|p| !p.is_empty()) {
        Some(provider) if !plausible_provider(&provider) => Err(format!("{provider} is not a provider name.")),
        provider => Ok(provider),
    }
}

/// The command of the option `auth` names.
fn pick(offered: Vec<AuthOption>, harness: Harness, auth: &str) -> Result<String, String> {
    offered
        .into_iter()
        .find(|option| option.id == auth)
        .and_then(|option| option.command)
        .ok_or_else(|| format!("{} has no such sign-in.", harness.label()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sign-in dialog offers the agent's own login first and then the key
    /// routes, with no hint under either, and a provider list only for pi.
    #[test]
    fn sign_in_choices_put_the_login_first_then_each_key() {
        let claude = sign_in_choices(Harness::ClaudeCode);
        let ids: Vec<(&str, bool)> = claude.options.iter().map(|o| (o.id.as_str(), o.needs_key)).collect();
        assert_eq!(ids, [("claudeai", false), ("api_key", true)]);
        assert_eq!(claude.options[1].label, "Anthropic API key");
        assert!(claude.providers.is_empty());

        let codex = sign_in_choices(Harness::Codex);
        assert_eq!(codex.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["chatgpt", "api_key"]);
        assert!(codex.options.iter().all(|o| o.hint.is_none() && o.command.is_none()));

        let pi = sign_in_choices(Harness::Pi);
        assert_eq!(pi.options.iter().map(|o| o.needs_key).collect::<Vec<_>>(), [false, true]);
        assert!(pi.providers.iter().any(|p| p.id == "anthropic"));
        assert!(!pi.providers.iter().any(|p| p.id == "openai-codex"), "openai-codex takes no key");

        for harness in [Harness::Grok, Harness::Fx, Harness::OpenCode, Harness::Antigravity] {
            assert!(sign_in_choices(harness).options.is_empty());
        }
    }

    /// The Agents page offers the same key route for Claude, and
    /// `add_agent_account` accepts only what that list holds.
    #[test]
    fn claude_takes_a_key_on_the_agents_page() {
        let key = auth_options(Harness::ClaudeCode, None).into_iter().find(|o| o.id == "api_key").unwrap();
        assert!(key.needs_key && key.command.is_none());
    }

    /// The helper Dray writes is the one it recognises on sign-out, and a
    /// path a shell can't quote is refused rather than written.
    #[test]
    fn claude_key_helper_round_trips() {
        let helper = claude_key_helper(Path::new("/home/a/.dray/secrets/saved/ANTHROPIC_API_KEY")).unwrap();
        assert_eq!(helper, "cat '/home/a/.dray/secrets/saved/ANTHROPIC_API_KEY'");
        assert!(is_dray_key_helper(&helper));
        assert!(!is_dray_key_helper("~/bin/my-key-helper.sh"));
        assert!(claude_key_helper(Path::new("/home/o'neil/ANTHROPIC_API_KEY")).is_none());
    }

    /// agy 1.5.31's own two spellings, and its signed-out line, which names
    /// nobody.
    #[test]
    fn reads_who_agy_says_is_signed_in() {
        assert_eq!(agy_signed_in_as("Signed in as asha@example.com.").as_deref(), Some("asha@example.com"));
        assert_eq!(agy_signed_in_as("Signed in as asha@example.com (my-project).\n").as_deref(), Some("asha@example.com"));
        assert_eq!(agy_signed_in_as("Error: not signed in; run 'agy.exe login' to sign in"), None);
    }

    /// The two spellings of an fx provider are both real and neither derives
    /// from the other: the short one is what `fx login` takes, the long one is
    /// what `fx status --json` reports. A row whose pair drifted reads as
    /// permanently signed out while the button signs the right one in.
    #[test]
    fn every_fx_provider_has_both_spellings_and_a_label() {
        for (arg, wire, label) in FX_PROVIDERS {
            assert!(!arg.is_empty());
            assert!(!wire.is_empty());
            assert!(!label.is_empty());
        }
    }

    /// The captured `fx status --json` from a machine with all three connected.
    #[test]
    fn fx_reads_its_connected_providers_and_puts_the_sentence_on_one_row() {
        let status: FxStatus = serde_json::from_str(
            r#"{"model":"grok-4.6","auth":"Grok subscription",
                "connected_providers":["vercel-ai-gateway","codex","grok"]}"#,
        )
        .unwrap();

        assert_eq!(status.connected_providers.len(), 3);
        assert!(names(status.auth.as_deref(), "Grok"));
        // The sentence is about Grok, so it must not be drawn under the other
        // two — which is the whole of why the row asks rather than the harness.
        assert!(!names(status.auth.as_deref(), "Codex"));
        assert!(!names(status.auth.as_deref(), "Vercel AI Gateway"));
    }

    /// An fx that stops reporting a field must cost the detail, never the rows.
    #[test]
    fn fx_says_nothing_rather_than_failing_when_a_field_goes() {
        let status: FxStatus = serde_json::from_str(r#"{"model":"grok-4.6"}"#).unwrap();

        assert!(status.connected_providers.is_empty());
        assert!(!names(status.auth.as_deref(), "Grok"));
    }

    /// The captured `claude auth status --json`, every field present.
    #[test]
    fn claude_names_the_account_before_the_plan() {
        let status: ClaudeStatus = serde_json::from_str(
            r#"{"loggedIn":true,"authMethod":"claude.ai","email":"reader@example.com",
                "orgName":"Reader","subscriptionType":"max"}"#,
        )
        .unwrap();

        assert!(status.logged_in);
        assert_eq!(status.email.as_deref(), Some("reader@example.com"));
        assert_eq!(status.auth_method.as_deref(), Some("claude.ai"));
    }

    /// A `loggedIn: false` answer carrying nothing else still parses, or a
    /// signed-out Claude would read as a broken probe.
    #[test]
    fn claude_logged_out_carries_no_identity() {
        let status: ClaudeStatus = serde_json::from_str(r#"{"loggedIn":false}"#).unwrap();

        assert!(!status.logged_in);
        assert!(status.email.is_none());
    }

    /// Codex's own two captures, and the exit code on its own is not enough.
    ///
    /// The words are what make this safe against a future non-zero exit for
    /// some unrelated reason, and the code is what makes it safe against Codex
    /// rewording the sentence. Neither alone survived both captures — and the
    /// last case is the one that matters most: a failure Codex does not explain
    /// must not be reported as a login that is missing.
    #[test]
    fn codex_is_read_from_its_words_and_its_exit_code_together() {
        assert_eq!(codex_state(true, "Logged in using ChatGPT"), AccountState::LoggedIn);
        assert_eq!(codex_state(false, "Not logged in"), AccountState::LoggedOut);
        // Reworded and still signed in: the code carries it.
        assert_eq!(codex_state(true, "Authenticated as somebody"), AccountState::LoggedIn);
        // Exited clean and said otherwise: the words carry it.
        assert_eq!(
            codex_state(true, "Not logged in. Run `codex login`."),
            AccountState::LoggedOut
        );
        // Broke for some other reason and said nothing about a login: unknown,
        // never signed out.
        assert_eq!(
            codex_state(false, "error: config.toml is not valid"),
            AccountState::Unknown
        );
    }

    /// pi answers in snake case, which is a log line rather than a sentence
    /// about somebody's account.
    #[test]
    fn a_pi_reason_is_read_as_prose() {
        assert_eq!(
            humanize("credentials_not_configured".into()),
            "Credentials not configured"
        );
        assert_eq!(humanize(String::new()), "");
    }

    /// What pi 1.5.2 answers for a provider a pi extension registered, as
    /// captured against pi-claude-bridge. Only that reason marks one; a
    /// provider with no credential is an ordinary sign-out.
    #[test]
    fn pi_names_an_extension_provider_by_not_finding_it() {
        let read = |line: &str| serde_json::from_str::<PiCheck>(line).unwrap();

        assert!(read(r#"{"status":"not_ready","provider":"claude-bridge","reason":"provider_not_found"}"#)
            .is_unknown_provider());
        assert!(!read(r#"{"status":"not_ready","provider":"openai","reason":"credentials_not_configured"}"#)
            .is_unknown_provider());
        assert!(!read(r#"{"status":"ready","provider":"anthropic","authType":"oauth"}"#).is_unknown_provider());
    }

    /// The seed names what it can and never decides what exists — a provider pi
    /// serves that nobody listed draws its own id rather than vanishing.
    #[test]
    fn an_unlisted_pi_provider_is_still_named() {
        assert_eq!(pi_label("anthropic"), "Anthropic");
        assert_eq!(pi_label("something-new"), "something-new");
    }

    /// **pi's methods are per provider**, which the first draft got wrong: it
    /// offered OAuth and a key on every row, where eight of pi's providers have
    /// OAuth and `openai-codex` has no key at all. Both halves of that mistake
    /// are a control the reader can pick that ends in a refusal.
    #[test]
    fn pi_offers_a_provider_only_what_it_has() {
        let ids = |provider| -> Vec<String> {
            auth_options(Harness::Pi, Some(provider))
                .into_iter()
                .map(|option| option.id)
                .collect()
        };

        // Both, and it is one of the eight.
        assert_eq!(ids("anthropic"), vec!["oauth", "api_key"]);
        // Sign in with ChatGPT since pi 0.99, beside the key it always took.
        assert_eq!(ids("openai"), vec!["oauth", "api_key"]);
        // Renamed from `azure-openai-responses` in pi 1.0.3.
        assert_eq!(ids("azure"), vec!["api_key"]);
        // A subscription nobody holds a key for.
        assert_eq!(ids("openai-codex"), vec!["oauth"]);
        // The ordinary case: a key and nothing else.
        assert_eq!(ids("deepseek"), vec!["api_key"]);
        assert_eq!(ids("groq"), vec!["api_key"]);
        // Typed by the reader and unknown to this build, so both are offered
        // and pi is what refuses — the same reading the seed list takes.
        assert_eq!(ids("some-new-provider"), vec!["oauth", "api_key"]);
    }

    #[test]
    fn codex_on_a_provider_of_its_own_is_not_called_signed_out() {
        for own in ["model_provider = \"azure\"", "model = \"x\"\nmodel_provider='oss' # local\n[tui]"] {
            assert!(names_own_provider(own), "{own}");
        }
        for openai in ["", "model_provider = \"openai\"", "[profiles.work]\nmodel_provider = \"azure\"", "# model_provider = \"azure\""] {
            assert!(!names_own_provider(openai), "{openai}");
        }
    }

    #[test]
    fn an_api_key_in_the_environment_may_be_opencodes() {
        let holds = |name: &str, value: &str| holds_api_key([(name.into(), value.into())].into_iter());
        assert!(holds("ANTHROPIC_API_KEY", "k"));
        assert!(!holds("ANTHROPIC_API_KEY", ""));
        assert!(!holds("PATH", "/bin"));
    }

    #[test]
    fn a_key_in_opencodes_own_config_leaves_its_login_unread() {
        let state = |config: serde_json::Value| {
            let rows = unread_where_keyed(opencode_rows(&[]), config.as_object().unwrap());
            rows[0].state
        };
        let provider = |key: &str| serde_json::json!({ "provider": { "acme": { "options": { "apiKey": key } } } });
        assert_eq!(state(provider("{env:ACME}")), AccountState::Unknown);
        assert_eq!(state(provider("")), AccountState::LoggedOut);
        assert_eq!(state(serde_json::json!({})), AccountState::LoggedOut);
    }

    #[test]
    fn codex_uses_device_auth_only_on_a_server() {
        for (headless, expected) in [(false, "codex login"), (true, "codex login --device-auth")] {
            let offered = options(Harness::Codex, None, headless);
            let chatgpt = offered.iter().find(|o| o.id == "chatgpt").unwrap();
            assert_eq!(chatgpt.command.as_deref(), Some(expected));
            for method in [Some("chatgpt"), None] {
                assert_eq!(login_command(Harness::Codex, None, method, headless).as_deref(), Ok(expected));
            }

            let key = offered.iter().find(|o| o.id == "api_key").unwrap();
            assert!(key.needs_key && key.command.is_none());
            assert!(login_command(Harness::Codex, None, Some("api_key"), headless).is_err());
        }
    }

    #[test]
    fn the_expired_login_notice_matches_the_command_it_runs() {
        for harness in Harness::ALL {
            let command = login_command(harness, None, None, headless()).unwrap();
            assert_eq!(notice_login_command(harness), command);
            if harness != Harness::Codex {
                assert_eq!(login_command(harness, None, None, true).unwrap(), harness.login_command());
            }
        }
    }

    /// pi 1.5.1 signs a named provider in from the shell; with no name it
    /// still has only its TUI. A server adds `--no-browser`, since its browser
    /// opens nowhere the reader can see.
    #[test]
    fn pi_signs_in_from_the_shell_where_it_has_a_provider() {
        let oauth = |provider, headless| {
            options(Harness::Pi, provider, headless)
                .into_iter()
                .find(|option| option.id == "oauth")
                .unwrap()
        };

        assert_eq!(oauth(Some("anthropic"), false).command.as_deref(), Some("pi auth login anthropic"));
        assert_eq!(oauth(Some("anthropic"), false).hint, None);
        assert_eq!(
            oauth(Some("anthropic"), true).command.as_deref(),
            Some("pi auth login anthropic --no-browser")
        );
        assert_eq!(oauth(None, false).command.as_deref(), Some("pi"));
        assert_eq!(oauth(None, false).hint.as_deref(), Some(PI_TUI_HINT));
        assert_eq!(oauth(Some("x; touch /tmp/y"), false).command.as_deref(), Some("pi"));

        assert_eq!(
            login_command(Harness::Pi, Some("openai".into()), Some("oauth"), true).as_deref(),
            Ok("pi auth login openai --no-browser")
        );
        assert!(login_command(Harness::Pi, Some("a;b".into()), Some("oauth"), true).is_err());
    }

    /// OpenCode 2.4.1's `/api/integration`, trimmed to seven providers: four
    /// signed in, one of them lapsed, and three not.
    #[test]
    fn opencode_2_reads_its_providers_and_their_ways_in() {
        #[derive(Deserialize)]
        struct Body {
            data: Vec<Integration>,
        }
        let all = serde_json::from_str::<Body>(include_str!("fixtures/opencode_integrations.json"))
            .unwrap()
            .data;

        let rows = opencode_rows(&all);
        let named: Vec<(&str, AccountState, Option<&str>)> = rows
            .iter()
            .map(|r| (r.label.as_str(), r.state, r.auth_type.as_deref()))
            .collect();
        assert_eq!(
            named,
            [
                ("Anthropic", AccountState::LoggedIn, Some("OAuth")),
                ("OpenAI", AccountState::LoggedIn, Some("OAuth")),
                ("OpenCode", AccountState::LoggedOut, Some("API key")),
                ("xAI", AccountState::LoggedIn, Some("OAuth")),
            ]
        );
        assert!(rows.iter().all(|r| r.can_sign_out));
        assert_eq!(rows[2].detail.as_deref(), Some("Reconnect OpenCode Console to continue"));

        // Claude Agent signs in through Claude Code alone, which is still a way in.
        let offered: Vec<String> = opencode_providers(&all).into_iter().map(|p| p.id).collect();
        assert_eq!(offered,["302ai", "anthropic", "azure", "claude-agent", "openai", "opencode", "xai"]);

        let find = |id: &str| all.iter().find(|i| i.id == id).unwrap();
        // A plain key is pasted here; Azure's asks a question first, so it is
        // the terminal's.
        let key = &opencode_options(find("302ai"))[0];
        assert!(key.needs_key && key.command.is_none());
        let azure = &opencode_options(find("azure"))[0];
        assert_eq!(azure.command.as_deref(), Some("opencode auth login azure"));
        let openai = opencode_options(find("openai"));
        assert_eq!(openai[1].id, "chatgpt-token-sharing");
        assert_eq!(openai[1].label, "Sign in with ChatGPT");
        assert_eq!(
            openai[1].command.as_deref(),
            Some("opencode auth login openai --method chatgpt-token-sharing")
        );
    }

    /// A provider whose credential is structured rather than a key or a
    /// sign-in is not offered at all: there is no method this tab could draw
    /// for it, and a row that can be picked and then offers nothing is a dead
    /// end two clicks deep. It keeps its name, since a row for one can still
    /// appear from pi's own model list.
    #[test]
    fn a_structured_credential_is_not_offered_but_is_still_named() {
        let offered = providers_of(Harness::Pi);

        for id in ["amazon-bedrock", "google-vertex", "cloudflare-workers-ai"] {
            assert!(
                !offered.iter().any(|choice| choice.id == id),
                "{id} was offered with no way to sign into it"
            );
            assert_ne!(pi_label(id), id, "{id} lost its name");
        }
        assert!(offered.iter().any(|choice| choice.id == "anthropic"));
    }

    /// **A provider with one way in has nothing to change**, which is what the
    /// ⋯ menu words itself from. fx's Codex and Grok are a subscription each
    /// and offered "change sign-in method" for a form that could only ever
    /// show them the one command; they say Reauthorize now. Vercel keeps the
    /// change, having a gateway key beside the sign-in.
    #[test]
    fn only_a_provider_with_two_ways_in_can_change_method() {
        let changeable = |harness, provider| auth_options(harness, provider).len() > 1;

        assert!(!changeable(Harness::Fx, Some("codex")));
        assert!(!changeable(Harness::Fx, Some("grok")));
        assert!(changeable(Harness::Fx, Some("vercel")));

        // Both hold one credential and two ways of holding it, which bill
        // differently — the case the control exists for.
        assert!(changeable(Harness::ClaudeCode, None));
        assert!(changeable(Harness::Codex, None));

        // pi is per provider, the same split its methods are.
        assert!(changeable(Harness::Pi, Some("anthropic")));
        assert!(!changeable(Harness::Pi, Some("openai-codex")));
        assert!(!changeable(Harness::Pi, Some("deepseek")));
    }

    /// Every option that is not a key field carries the command it stands
    /// for, which the reader is shown and `run_agent_login` runs — so an option
    /// with neither a field nor a command is a step that asks for something and
    /// says nothing.
    #[test]
    fn every_option_is_a_field_or_a_command() {
        for harness in Harness::ALL {
            let providers = providers_of(harness);
            let cases: Vec<Option<&str>> = if providers.is_empty() {
                vec![None]
            } else {
                providers.iter().map(|p| Some(p.id.as_str())).collect()
            };

            for provider in cases {
                for option in auth_options(harness, provider) {
                    assert_eq!(
                        option.needs_key,
                        option.command.is_none(),
                        "{} / {provider:?} / {} is neither",
                        harness.label(),
                        option.id
                    );
                    if let Some(command) = &option.command {
                        assert!(!command.is_empty());
                    }
                }
            }
        }
    }

    /// Everything below reaches a process argument or a shell script, and pi's
    /// provider is the one the reader may type.
    #[test]
    fn a_typed_provider_is_judged_on_shape() {
        assert!(plausible_provider("anthropic"));
        assert!(plausible_provider("amazon-bedrock"));
        assert!(!plausible_provider(""));
        assert!(!plausible_provider("a b"));
        assert!(!plausible_provider("rm -rf /"));
        assert!(!plausible_provider("a;b"));
        assert!(!plausible_provider("$(whoami)"));
        assert!(!plausible_provider(&"x".repeat(65)));
    }

    /// Every harness that can be driven offers at least one way in, and every
    /// option it offers is one `add_agent_account` will accept — the list *is* the
    /// closed set, so an option nobody can take is a dead control.
    #[test]
    fn every_offered_option_is_one_that_can_be_taken() {
        for harness in Harness::ALL {
            let providers = providers_of(harness);
            let cases: Vec<Option<&str>> = if providers.is_empty() {
                vec![None]
            } else {
                providers.iter().map(|p| Some(p.id.as_str())).collect()
            };

            for provider in cases {
                let options = auth_options(harness, provider);
                assert!(
                    !options.is_empty(),
                    "{} offers no way in",
                    harness.label()
                );
                for option in &options {
                    assert!(!option.id.is_empty() && !option.label.is_empty());
                }
                // A key-taking option must be one of those that can take one,
                // or the field is drawn over a route that ends in a refusal.
                if options.iter().any(|o| o.needs_key) {
                    assert!(
                        matches!(harness, Harness::ClaudeCode | Harness::Codex | Harness::Pi | Harness::Omp),
                        "{} offers a key field it cannot honour",
                        harness.label()
                    );
                }
            }
        }
    }

    /// Only the harnesses with a key path take one, and an empty key never
    /// reaches any. Claude's real save is never called here: it writes this
    /// machine's own `~/.claude/settings.json` and Vault.
    #[tokio::test]
    async fn a_key_is_refused_where_it_cannot_land() {
        // Grok has no key form at all, so no option of its own carries one —
        // which is what makes this a refusal rather than a spawn.
        assert!(add_agent_account(Harness::Grok, None, "api_key".into(), Some("sk-test".into()))
            .await
            .is_err());
        assert!(add_agent_account(Harness::ClaudeCode, None, "api_key".into(), Some("  ".into()))
            .await
            .is_err());

        // A real option, no key behind it.
        assert!(add_agent_account(Harness::Codex, None, "api_key".into(), None)
            .await
            .is_err());
        assert!(add_agent_account(
            Harness::Codex,
            None,
            "api_key".into(),
            Some("   ".into())
        )
        .await
        .is_err());

        // An option nobody offered.
        assert!(add_agent_account(Harness::Fx, Some("grok".into()), "api_key".into(), Some("k".into()))
            .await
            .is_err());
    }

    /// A provider that reaches a command line is judged first, whatever it was
    /// asked to do.
    #[tokio::test]
    async fn a_bad_provider_never_reaches_a_cli() {
        assert!(add_agent_account(
            Harness::Pi,
            Some("../../etc".into()),
            "api_key".into(),
            Some("k".into())
        )
        .await
        .is_err());
        assert!(sign_out_agent(Harness::Fx, Some("anthropic".into())).await.is_err());
        assert!(sign_out_agent(Harness::Pi, Some("a b".into())).await.is_err());
        // fx signs out one of three, so it must be told which.
        assert!(sign_out_agent(Harness::Fx, None).await.is_err());
    }

    /// What the CLIs on *this* machine actually answer.
    ///
    /// `#[ignore]` for the reason `pi/models.rs`'s own live test is: it spawns
    /// four real binaries and its result depends on who is signed in, so it is
    /// run by hand — `cargo test what_the_installed_agents_answer -- --ignored
    /// --nocapture` — when one of these CLIs changes what it says. Every parser
    /// above was written against a capture from this, and it is how the next
    /// wire-format move gets caught.
    #[tokio::test]
    #[ignore]
    async fn what_the_installed_agents_answer() {
        for agent in agent_accounts(String::new()).await {
            println!(
                "{} installed={} providers={} error={:?}",
                agent.label,
                agent.installed,
                agent.providers.len(),
                agent.error
            );
            for account in &agent.accounts {
                println!(
                    "    {:?} {} [{}] auth={:?} out={} {:?}",
                    account.state,
                    account.label,
                    account.provider.as_deref().unwrap_or("-"),
                    account.auth_type,
                    account.can_sign_out,
                    account.detail
                );
            }
            // An installed CLI answering with neither rows nor a reason is the
            // one shape the tab can draw nothing honest for.
            assert!(
                !agent.installed || !agent.accounts.is_empty() || agent.error.is_some(),
                "{} answered nothing at all",
                agent.label
            );
        }
    }
}

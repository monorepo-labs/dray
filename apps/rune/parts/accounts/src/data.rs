//! What the server answers this tab with. The core's own types only serialize,
//! and these are lenient besides: a field a server does not send reads as empty.

use dray_core::harness::Harness;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use ui_base::Value;
use ui_signin::{Account, AccountState};

/// The agents by the names they have on the wire, in the picker's order.
pub mod harness {
    pub const CLAUDE_CODE: &str = "claude_code";
    pub const CODEX: &str = "codex";
    pub const PI: &str = "pi";
    pub const OMP: &str = "omp";
    pub const FX: &str = "fx";
    pub const GROK: &str = "grok";
    pub const OPEN_CODE: &str = "opencode";
    pub const ANTIGRAVITY: &str = "antigravity";
    /// Ahead of an added agent's id.
    pub const ACP: &str = "acp:";

    pub const ORDER: [&str; 8] = [CLAUDE_CODE, CODEX, PI, OMP, FX, GROK, OPEN_CODE, ANTIGRAVITY];
}

/// The agents with something to add rather than only something to change: their
/// providers go past the rows on screen.
pub const MANY_ACCOUNTS: [Harness; 3] = [Harness::Pi, Harness::Omp, Harness::OpenCode];

/// A row's second line: how, then who. Signed out, the reason, which the dot
/// cannot carry.
pub fn subtext(account: &Account) -> Option<String> {
    let unsaid = match account.state {
        AccountState::LoggedIn => {
            let known = [&account.auth_type, &account.detail].map(|s| s.as_deref().filter(|s| !s.is_empty()));
            let said: Vec<&str> = known.into_iter().flatten().collect();
            return (!said.is_empty()).then(|| said.join(" · "));
        }
        AccountState::LoggedOut => "Not signed in",
        AccountState::Unknown => "Couldn't tell",
    };
    Some(account.detail.clone().unwrap_or_else(|| unsaid.into()))
}

/// Whether it is a key. Anything else signs in as somebody.
pub fn keyed(account: &Account) -> bool {
    let how = account.auth_type.as_deref();
    how.is_some_and(|how| how.to_lowercase().contains("key"))
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Availability {
    pub harness: String,
    pub available: bool,
    pub label: String,
    pub reason: String,
    pub install_command: Option<String>,
    pub docs_url: Option<String>,
    pub acp: Option<AcpInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AcpInfo {
    pub icon: Option<String>,
    pub command: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RegistryAgent {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
}

/// The half of `get_integrations` this tab reads.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Integrations {
    pub github: Option<Tracker>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tracker {
    pub user_id: String,
}

/// A reply as its type, or why not in a reader's words.
pub fn read<T: DeserializeOwned>(reply: ui_base::Reply) -> Result<T, String> {
    let value: Value = reply.map_err(|e| ui_base::error_text(&e))?;
    serde_json::from_value(value).map_err(|e| e.to_string())
}

/// [`read`] for a list. An entry this build cannot read is left out, and the
/// rest stand.
pub fn read_list<T: DeserializeOwned>(reply: ui_base::Reply) -> Result<Vec<T>, String> {
    let read_one = |item| serde_json::from_value(item).map_err(|e| log::warn!("left an entry out: {e}"));
    let items: Vec<Value> = read(reply)?;
    Ok(items.into_iter().filter_map(|item| read_one(item).ok()).collect())
}

/// The sign-in option behind the method a row reports: the row says what the
/// CLI calls it, the form picks by id. A label nobody listed picks nothing.
pub fn auth_id(auth_type: Option<&str>) -> Option<&'static str> {
    Some(match auth_type? {
        "Claude subscription" => "claudeai",
        "Anthropic Console" => "console",
        "Anthropic API key" | "OpenAI API key" | "API key" => "api_key",
        "ChatGPT subscription" => "chatgpt",
        "OAuth" => "oauth",
        _ => return None,
    })
}

/// What an agent with no CLI says: the plain absence in two words, any other
/// reason in its own.
pub fn missing_words(reason: Option<&str>) -> &str {
    match reason {
        Some(why) if !why.is_empty() && !why.contains("isn't installed") => why,
        _ => "Not installed",
    }
}

/// `cliFixCommand("no_cli", true)`: how `gh` is installed on this machine. None
/// on Linux, which has a set of steps per distribution instead.
pub const fn gh_install() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("brew install gh")
    } else if cfg!(windows) {
        Some("winget install GitHub.cli")
    } else {
        None
    }
}

pub const GH_LINUX_PAGE: &str = "https://github.com/cli/cli/blob/trunk/docs/install_linux.md";

/// What the reader's computer is called in a sentence (`MACHINE`).
pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::json;

    fn account(more: Value) -> Account {
        serde_json::from_value(more).unwrap()
    }

    #[test]
    fn a_row_says_how_then_who() {
        let both = json!({ "label": "Claude", "state": "logged_in", "authType": "Claude subscription", "detail": "ada@example.com · max" });
        assert_eq!(
            subtext(&account(both)).as_deref(),
            Some("Claude subscription · ada@example.com · max")
        );
        let how = json!({ "label": "fx", "state": "logged_in", "authType": "OAuth" });
        assert_eq!(subtext(&account(how)).as_deref(), Some("OAuth"));
        let neither = json!({ "label": "fx", "state": "logged_in", "detail": null });
        assert_eq!(subtext(&account(neither)), None);
    }

    #[test]
    fn a_row_not_signed_in_says_why() {
        let why = json!({ "label": "pi", "state": "logged_out", "detail": "Token expired" });
        assert_eq!(subtext(&account(why)).as_deref(), Some("Token expired"));
        let out = json!({ "label": "pi", "state": "logged_out" });
        assert_eq!(subtext(&account(out)).as_deref(), Some("Not signed in"));
        let unsure = json!({ "label": "pi", "state": "unknown" });
        assert_eq!(subtext(&account(unsure)).as_deref(), Some("Couldn't tell"));
        // A state a later server names is one this build could not tell.
        let later = json!({ "label": "pi", "state": "expiring" });
        assert_eq!(account(later).state, AccountState::Unknown);
    }

    #[test]
    fn an_entry_that_cannot_be_read_goes_alone() {
        let fine = |id: &str| json!({ "id": id, "label": id });
        let reply = json!([fine("goose"), { "id": 7 }, fine("amp"), null]);
        let agents = read_list::<RegistryAgent>(Ok(reply)).unwrap();
        assert_eq!(
            agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["goose", "amp"]
        );
        assert!(read_list::<RegistryAgent>(Ok(json!("nothing"))).is_err());
    }

    #[test]
    fn a_key_wears_the_key_icon() {
        assert!(keyed(&account(json!({ "authType": "OpenAI API key" }))));
        assert!(!keyed(&account(json!({ "authType": "OAuth" }))));
        assert!(!keyed(&account(json!({}))));
    }

    #[test]
    fn a_method_is_matched_back_to_its_option() {
        assert_eq!(auth_id(Some("Claude subscription")), Some("claudeai"));
        assert_eq!(auth_id(Some("Anthropic Console")), Some("console"));
        assert_eq!(auth_id(Some("Anthropic API key")), Some("api_key"));
        assert_eq!(auth_id(Some("ChatGPT subscription")), Some("chatgpt"));
        assert_eq!(auth_id(Some("OpenAI API key")), Some("api_key"));
        assert_eq!(auth_id(Some("OAuth")), Some("oauth"));
        assert_eq!(auth_id(Some("API key")), Some("api_key"));
        assert_eq!(auth_id(Some("toString")), None);
        assert_eq!(auth_id(None), None);
    }

    #[test]
    fn a_missing_agent_says_so_in_two_words_or_in_its_own() {
        assert_eq!(missing_words(None), "Not installed");
        assert_eq!(missing_words(Some("")), "Not installed");
        assert_eq!(
            missing_words(Some("Codex isn't installed on this Mac.")),
            "Not installed"
        );
        let old = "This Codex is too old to drive.";
        assert_eq!(missing_words(Some(old)), old);
    }

    /// `pr.test.ts`'s `no_cli` cases, for the machine this runs on.
    #[test]
    fn gh_is_installed_the_way_this_machine_installs_things() {
        let expected = match std::env::consts::OS {
            "macos" => Some("brew install gh"),
            "windows" => Some("winget install GitHub.cli"),
            _ => None,
        };
        assert_eq!(gh_install(), expected);
    }
}

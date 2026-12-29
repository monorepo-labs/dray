//! What the server says of accounts. The core only writes these, so they are
//! spelled again to be read; a test holds the two together.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use ui_base::Value;
use ui_base::dray_core::harness::Harness;

/// One way of signing in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthOption {
    pub id: String,
    pub label: String,
    /// Whether taking it means pasting a key.
    pub needs_key: bool,
    /// What the reader runs, where Dray can't.
    pub command: Option<String>,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProviderChoice {
    pub id: String,
    pub label: String,
}

/// The ways in a dialog offers: the agent's own login first, then the key
/// routes. Empty where the login is the only way in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SignInChoices {
    pub options: Vec<AuthOption>,
    pub providers: Vec<ProviderChoice>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountState {
    LoggedIn,
    LoggedOut,
    /// The probe could not run, which is not the same as signed out.
    #[default]
    #[serde(other)]
    Unknown,
}

/// One credential an agent holds.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Account {
    pub provider: Option<String>,
    pub label: String,
    pub state: AccountState,
    pub detail: Option<String>,
    pub auth_type: Option<String>,
    pub can_sign_out: bool,
    pub can_change_method: bool,
    pub signs_in_elsewhere: bool,
}

/// One agent's whole answer.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccounts {
    pub harness: Harness,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub installed: bool,
    #[serde(default, deserialize_with = "each")]
    pub accounts: Vec<Account>,
    #[serde(default, deserialize_with = "each")]
    pub providers: Vec<ProviderChoice>,
    #[serde(default)]
    pub provider_freeform: bool,
    #[serde(default)]
    pub login_hint: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

impl AgentAccounts {
    /// Installed, and known to hold no sign-in. One that couldn't be asked is not.
    pub fn signed_out(&self) -> bool {
        let out = |a: &Account| a.state == AccountState::LoggedOut;
        self.installed && self.error.is_none() && self.accounts.iter().all(out)
    }

    /// Whether it is signed in to `provider`.
    pub fn holds(&self, provider: &str) -> bool {
        let of = |a: &&Account| a.provider.as_deref() == Some(provider);
        self.accounts
            .iter()
            .filter(of)
            .any(|a| a.state == AccountState::LoggedIn)
    }
}

/// A started login: its page, and the code to type there for a device flow. No
/// `Debug`, since either signs in whoever holds it.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LoginStart {
    pub url: String,
    pub code: Option<String>,
}

/// A reply's list, less any entry this build can't read.
pub(crate) fn list<T: DeserializeOwned>(reply: Value) -> Vec<T> {
    match reply {
        Value::Array(all) => all.into_iter().filter_map(read).collect(),
        _ => Vec::new(),
    }
}

/// The same for a list inside an entry, so one bad account doesn't take its agent.
fn each<'de, D: Deserializer<'de>, T: DeserializeOwned>(reply: D) -> Result<Vec<T>, D::Error> {
    Value::deserialize(reply).map(list)
}

pub(crate) fn read<T: DeserializeOwned>(value: Value) -> Option<T> {
    serde_json::from_value(value)
        // Never the error: it can quote the reply, and one of these is a sign-in link.
        .inspect_err(|_| log::warn!("sign-in: unread {}", std::any::type_name::<T>()))
        .ok()
}

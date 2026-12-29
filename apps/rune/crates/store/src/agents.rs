//! Which agents this server can run, and what each says it still needs.

use dray_core::events::ApprovalPolicy;
use dray_core::harness::Harness;
use dray_core::harness::acp_agent::auth::AuthMethod;
use serde::Deserialize;

/// One answer of `agent_availability` (the core keeps its own type private).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub harness: Harness,
    pub available: bool,
    pub label: String,
    /// Why it can't run, as the server words it.
    #[serde(default)]
    pub reason: String,
    pub install_command: Option<String>,
    pub docs_url: Option<String>,
    #[serde(default)]
    pub login_command: String,
    /// What is left to do once `login_command` has run.
    pub login_hint: Option<String>,
    /// Set for an agent added over ACP.
    pub acp: Option<Acp>,
}

/// What a server says of an agent added to it, whichever server that is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Added {
    pub label: Option<String>,
    /// The registry's icon as a `data:` URL.
    pub icon: Option<String>,
    pub(crate) stances: Option<Vec<ApprovalPolicy>>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Acp {
    /// The registry's icon as a `data:` URL.
    pub icon: Option<String>,
    /// The ways it offers to be signed in that Dray can run.
    #[serde(default)]
    pub sign_in: Vec<AuthMethod>,
    #[serde(default)]
    pub signed_out: bool,
    /// The stances it can honour, read off the modes it offers.
    pub stances: Option<Vec<ApprovalPolicy>>,
}

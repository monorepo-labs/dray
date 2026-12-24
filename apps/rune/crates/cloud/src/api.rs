//! The Sandboxes page's calls for one account, and what its answers say.

use std::collections::BTreeMap;

pub use dray_core::byo_boat::agents::BaseAgents;
pub use dray_core::byo_boat::{AppFailure, BaseJob, BaseSetup, BaseStatus, BoatBase, SignIns, SignedIn};
pub use dray_core::projects::GithubRepo;
use futures::FutureExt;
use futures::future::BoxFuture;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::{AutoRebuild, BoatAccount, BoatSizes, Cloud, Error, LOCAL, ProjectSave, SignInAgent, compare_versions};

/// A call's answer, once awaited. It is sent when made, not when awaited.
pub type Answer<T> = BoxFuture<'static, Result<T, Error>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignInState {
    /// On the reader, at the login's page.
    Waiting,
    /// A pasted code on its way to the login.
    Checking,
    Done,
    Failed,
    /// Making the sandbox ready and starting the login, or a step this build
    /// cannot spell.
    #[default]
    #[serde(other)]
    Working,
}

/// One sign-in as its dialog draws it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SignInProgress {
    pub agent: String,
    /// The step it is on, labelled for the dialog: "Creating sandbox".
    pub step: String,
    pub state: SignInState,
    pub url: Option<String>,
    pub code: Option<String>,
    /// Whether the page gives back a code to paste here.
    pub paste: bool,
    pub error: Option<String>,
    /// Failed because the reader took longer than the login waits, or its
    /// sandbox stopped under it: a fresh start gives a new link.
    pub expired: bool,
}

/// The sign-ins sandbox, which every new base starts as a copy of.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoatHome {
    pub dray: Option<String>,
    /// `Some(None)` where they were never read, and `None` from a server too
    /// old to say.
    #[serde(deserialize_with = "said")]
    pub agents: Option<Option<BaseAgents>>,
    pub exists: bool,
    pub updating: bool,
    /// Why the last update failed.
    pub error: Option<String>,
}

fn said<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// The release channel an update is taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Stable,
    Beta,
}

/// The calls for one account, each on the server it names, which holds the key.
#[derive(Clone)]
pub struct SandboxApi {
    cloud: Cloud,
    id: String,
}

impl SandboxApi {
    fn call<T: DeserializeOwned + Send + 'static>(&self, server: &str, cmd: &str, args: Value) -> Answer<T> {
        self.cloud.call_for(&self.id, cmd, args, server)
    }

    /// For a call that answers nothing worth reading.
    fn done(&self, server: &str, cmd: &str, args: Value) -> Answer<()> {
        self.call::<Value>(server, cmd, args).map(|r| r.map(drop)).boxed()
    }

    pub fn account(&self, server: &str) -> Answer<BoatAccount> {
        self.call(server, "boat_account", json!({}))
    }

    pub fn connect(&self, server: &str, key: &str) -> Answer<BoatAccount> {
        self.call(server, "boat_connect", json!({ "key": key }))
    }

    pub fn disconnect(&self, server: &str) -> Answer<()> {
        self.done(server, "boat_disconnect", json!({}))
    }

    pub fn sign_ins(&self, server: &str) -> Answer<SignIns> {
        self.call(server, "boat_sign_ins", json!({}))
    }

    pub fn sign_in_start(&self, server: &str, agent: SignInAgent) -> Answer<SignInProgress> {
        self.call(server, "boat_sign_in_start", json!({ "agent": agent }))
    }

    pub fn sign_in_key(
        &self,
        server: &str,
        agent: SignInAgent,
        auth: &str,
        key_provider: Option<&str>,
        key: &str,
    ) -> Answer<SignInProgress> {
        let args = json!({ "agent": agent, "auth": auth, "keyProvider": key_provider, "key": key });
        self.call(server, "boat_sign_in_key", args)
    }

    pub fn sign_in_progress(&self, server: &str) -> Answer<Option<SignInProgress>> {
        self.call(server, "boat_sign_in_progress", json!({}))
    }

    pub fn sign_in_code(&self, server: &str, code: &str) -> Answer<()> {
        self.done(server, "boat_sign_in_code", json!({ "code": code }))
    }

    pub fn sign_in_cancel(&self, server: &str) -> Answer<()> {
        self.done(server, "boat_sign_in_cancel", json!({}))
    }

    pub fn github_repos(&self, server: &str) -> Answer<Vec<GithubRepo>> {
        self.call(server, "boat_github_repos", json!({}))
    }

    pub fn bases(&self, server: &str) -> Answer<Vec<BoatBase>> {
        let read = self.call::<Vec<Value>>(server, "boat_bases", json!({}));
        // One a newer server describes in words this build lacks costs its own
        // row, never the list.
        let row = |base| {
            serde_json::from_value(base)
                .inspect_err(|e| log::warn!("could not read a base: {e}"))
                .ok()
        };
        read.map(move |r| r.map(|rows| rows.into_iter().filter_map(row).collect()))
            .boxed()
    }

    pub fn save_setup(&self, server: &str, repo: &str, setup: &ProjectSave) -> Answer<BoatBase> {
        self.call(server, "boat_base_save_setup", json!({ "repo": repo, "setup": setup }))
    }

    /// The saved env values by name, which come with nothing else.
    pub fn reveal(&self, server: &str, repo: &str) -> Answer<BTreeMap<String, String>> {
        self.call(server, "boat_base_reveal", json!({ "repo": repo }))
    }

    pub fn build(&self, server: &str, repo: &str, current: bool) -> Answer<BoatBase> {
        self.call(server, "boat_base_build", json!({ "repo": repo, "current": current }))
    }

    pub fn cancel(&self, server: &str, repo: &str) -> Answer<BoatBase> {
        self.call(server, "boat_base_cancel", json!({ "repo": repo }))
    }

    pub fn log(&self, server: &str, repo: &str, step: &str) -> Answer<String> {
        self.call(server, "boat_base_log", json!({ "repo": repo, "step": step }))
    }

    pub fn remove(&self, server: &str, repo: &str) -> Answer<()> {
        self.done(server, "boat_base_delete", json!({ "repo": repo }))
    }

    pub fn sizes(&self, server: &str) -> Answer<BoatSizes> {
        self.call(server, "boat_sizes", json!({}))
    }

    pub fn set_size(&self, server: &str, size: &str) -> Answer<()> {
        self.done(server, "boat_set_size", json!({ "size": size }))
    }

    pub fn update_dray(&self, server: &str, repo: &str, channel: Channel, at_least: &str) -> Answer<BoatBase> {
        let args = json!({ "repo": repo, "channel": channel, "atLeast": at_least });
        self.call(server, "boat_base_update_dray", args)
    }

    /// `auto` in UTC ([`crate::auto_to_utc`]); `None` rebuilds it never.
    pub fn set_auto(&self, server: &str, repo: &str, auto: Option<AutoRebuild>) -> Answer<BoatBase> {
        self.call(server, "boat_base_set_auto", json!({ "repo": repo, "auto": auto }))
    }

    pub fn home(&self, server: &str) -> Answer<BoatHome> {
        self.call(server, "boat_home", json!({}))
    }

    pub fn update_home_dray(&self, server: &str, channel: Channel, at_least: &str) -> Answer<BoatHome> {
        let args = json!({ "channel": channel, "atLeast": at_least });
        self.call(server, "boat_home_update_dray", args)
    }

    pub fn update_agents(&self, server: &str, repo: &str) -> Answer<BoatBase> {
        self.call(server, "boat_base_update_agents", json!({ "repo": repo }))
    }

    pub fn update_home_agents(&self, server: &str) -> Answer<BoatHome> {
        self.call(server, "boat_home_update_agents", json!({}))
    }

    pub fn home_connect(&self, server: &str) -> Answer<String> {
        self.call(server, "boat_home_connect", json!({}))
    }

    pub fn home_disconnect(&self, server: &str) -> Answer<()> {
        self.done(server, "boat_home_disconnect", json!({}))
    }

    pub fn home_acp_begin(&self, server: &str, agent: &str) -> Answer<()> {
        self.done(server, "boat_home_acp_begin", json!({ "agent": agent }))
    }

    pub fn home_acp_finish(&self, server: &str, agent: &str) -> Answer<SignIns> {
        self.call(server, "boat_home_acp_finish", json!({ "agent": agent }))
    }
}

impl Cloud {
    /// The Sandboxes page's calls for account `id`.
    pub fn sandbox_api(&self, id: &str) -> SandboxApi {
        SandboxApi {
            cloud: self.clone(),
            id: id.into(),
        }
    }

    /// The newest Dray release on the app's channel, read by the app as a
    /// server row's is. `None` where the releases couldn't be read.
    pub fn latest_dray(&self, channel: Channel) -> BoxFuture<'static, Option<String>> {
        let beta = channel == Channel::Beta;
        self.invoke::<Option<String>>(LOCAL, "latest_dray", json!({ "beta": beta }))
            .map(|read| read.ok().flatten())
            .boxed()
    }
}

/// Whether a sandbox's Dray is older than `latest`. One that says none predates
/// saying, so is behind anything out.
pub fn dray_behind(have: Option<&str>, latest: Option<&str>) -> bool {
    let Some(latest) = latest else { return false };
    have.is_none_or(|have| have.is_empty() || compare_versions(have, latest).is_lt())
}

/// Whether a newer version of an agent on a base or the sign-ins sandbox is
/// out, as its server's daily check last found. Unread, no.
pub fn agents_behind(agents: Option<&BaseAgents>) -> bool {
    agents.is_some_and(|a| !a.behind.is_empty())
}

/// Whether to offer Update agents on the sign-ins sandbox: one behind, or one
/// never read. The daily check reads it only with the switch on, and it has no
/// menu to ask from. An older server says nothing at all and gets no offer.
pub fn offers_home_agents(home: Option<&BoatHome>) -> bool {
    let Some(home) = home.filter(|h| h.exists && !h.updating) else {
        return false;
    };
    match &home.agents {
        None => false,
        Some(None) => true,
        Some(read) => agents_behind(read.as_ref()),
    }
}

/// A sign-in row's detail, "Plus · a@b.dev", from what the agent's CLI reported.
pub fn signed_in_detail(signed: Option<&SignedIn>) -> String {
    let Some(signed) = signed else {
        return "Not signed in".into();
    };
    let plan = signed.plan.as_deref().filter(|p| !p.is_empty()).map(|plan| match plan {
        "prolite" => "Pro Lite".into(),
        "promax" => "Pro Max".into(),
        "edu_plus" => "Edu Plus".into(),
        "edu_pro" => "Edu Pro".into(),
        plan => {
            let mut rest = plan.chars();
            let first = rest.next().map(|c| c.to_uppercase().to_string());
            format!("{}{}", first.unwrap_or_default(), rest.as_str().replace('_', " "))
        }
    });
    let parts = [signed.method.clone(), plan, signed.who.clone()];
    let said: Vec<_> = parts.into_iter().flatten().filter(|p| !p.is_empty()).collect();
    match said.is_empty() {
        true => "Signed in".into(),
        false => said.join(" · "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, server};

    fn signed(who: Option<&str>, plan: Option<&str>) -> String {
        let signed: SignedIn =
            serde_json::from_value(json!({ "who": who, "plan": plan, "at": "2026-12-07T10:00:00Z" })).unwrap();
        signed_in_detail(Some(&signed))
    }

    #[test]
    fn a_sign_in_reads_as_its_plan_and_email() {
        assert_eq!(signed(Some("a@b.dev"), Some("plus")), "Plus · a@b.dev");
        assert_eq!(signed(Some("a@b.dev"), Some("prolite")), "Pro Lite · a@b.dev");
        assert_eq!(
            signed(Some("a@b.dev"), Some("self_serve_business_prolite")),
            "Self serve business prolite · a@b.dev"
        );
    }

    #[test]
    fn a_sign_in_whose_cli_named_nobody_still_says_something() {
        assert_eq!(signed(Some("octocat"), None), "octocat");
        assert_eq!(signed(None, None), "Signed in");
        assert_eq!(signed_in_detail(None), "Not signed in");
    }

    fn base(agents: Value) -> BoatBase {
        serde_json::from_value(json!({ "repo": "o/app", "status": "ready", "agents": agents })).unwrap()
    }

    #[test]
    fn agents_follow_the_servers_last_check() {
        let behind = |agents| agents_behind(base(agents).agents.as_ref());
        assert!(behind(json!({ "on": { "codex": "0.170.0" }, "behind": ["codex"] })));
        assert!(!behind(json!({ "on": { "codex": "0.170.0" }, "behind": [] })));
        assert!(!behind(Value::Null));
        // An older server's base says nothing of them, and reads as current.
        let old: BoatBase = serde_json::from_value(json!({ "repo": "o/app", "status": "ready" })).unwrap();
        assert!(!agents_behind(old.agents.as_ref()));
    }

    fn home(more: Value) -> BoatHome {
        let mut home = json!({ "dray": null, "exists": true, "updating": false, "error": null });
        home.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value(home).unwrap()
    }

    #[test]
    fn a_home_never_read_is_offered_its_agents() {
        let offers = |more| offers_home_agents(Some(&home(more)));
        // The switch off would leave it unread for good.
        assert!(offers(json!({ "agents": null })));
        assert!(offers(json!({ "agents": { "on": {}, "behind": ["codex"] } })));
        assert!(!offers(
            json!({ "agents": { "on": { "codex": "0.179.0" }, "behind": [] } })
        ));
    }

    #[test]
    fn no_home_a_busy_one_or_an_older_server_is_offered_nothing() {
        let offers = |more| offers_home_agents(Some(&home(more)));
        assert!(!offers(json!({ "exists": false, "agents": null })));
        assert!(!offers(json!({ "updating": true, "agents": null })));
        assert!(!offers(json!({})));
        assert!(!offers_home_agents(None));
    }

    #[test]
    fn an_update_is_offered_only_below_the_newest_release() {
        assert!(dray_behind(Some("0.26.0"), Some("0.27.0")));
        assert!(!dray_behind(Some("0.27.0"), Some("0.27.0")));
        assert!(!dray_behind(Some("0.28.0-beta.1"), Some("0.27.0")));
        // A sandbox that never said its Dray is taken for behind.
        assert!(dray_behind(None, Some("0.27.0")));
        // The releases couldn't be read.
        assert!(!dray_behind(Some("0.1.0"), None));
    }

    #[tokio::test]
    async fn an_accounts_calls_name_it_and_an_older_server_is_refused() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        cloud.set_servers(vec![server("old", json!({ "name": "Old", "release": "0.29.0" }))]);
        fake.on("boat_bases", |_, _| {
            Ok(json!([
                { "repo": "o/new", "status": "building", "job": "teleport" },
                { "repo": "o/app", "status": "building" },
            ]))
        });
        fake.on("boat_disconnect", |_, _| Ok(Value::Null));
        fake.on("latest_dray", |_, args| Ok(json!(format!("beta {}", args["beta"]))));
        let bases = |id: &str, server: &str| cloud.sandbox_api(id).bases(server);
        assert_eq!(bases("boat", "old").await.unwrap()[0].status, BaseStatus::Building);
        assert_eq!(bases("e2b", "old").await.unwrap_err().too_old.as_deref(), Some("old"));
        assert!(bases("e2b", LOCAL).await.is_ok());
        assert_eq!(
            fake.calls("boat_bases"),
            [("old".into(), json!({})), (LOCAL.into(), json!({ "provider": "e2b" }))]
        );
        assert_eq!(cloud.sandbox_api("boat").disconnect(LOCAL).await, Ok(()));
        assert_eq!(cloud.latest_dray(Channel::Beta).await.as_deref(), Some("beta true"));
    }
}

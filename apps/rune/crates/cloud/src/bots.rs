//! Cloud for bots (#1862): one Dray-hosted machine all the reader's cloud bots
//! share, on a monthly plan bought from the app. Read from the site's
//! `/api/app/cloud/bots` through the local server's sign-in (`cloud_api`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use dray_core::bots::Bot;
use dray_core::harness::Harness;
use futures::FutureExt;
use futures::future::{BoxFuture, join, try_join};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::{Answer, Cloud, Error, LOCAL};

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BotsOrg {
    pub id: String,
    pub name: String,
    pub slug: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BotsPlan {
    pub name: String,
    pub status: String,
    pub period_end: String,
    /// It stops at the period's end rather than renewing.
    pub ends: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BotsHours {
    pub used: f64,
    pub included: f64,
    pub extra: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BotsMachine {
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudBots {
    /// The site can take money: without it nothing can be bought.
    pub payments: bool,
    pub price_cents: f64,
    pub included_hours: f64,
    pub cents_per_hour: f64,
    /// What Buy hours offers, in dollars.
    pub credit_dollars: Vec<f64>,
    /// The org billed: the oldest one the reader owns.
    pub org: Option<BotsOrg>,
    pub plan: Option<BotsPlan>,
    pub hours: Option<BotsHours>,
    pub machine: Option<BotsMachine>,
}

/// The plan as last read, and why the newest read failed.
#[derive(Clone, Debug, Default)]
pub struct CloudBotsState {
    pub bots: Option<Arc<CloudBots>>,
    pub error: Option<String>,
}

/// How long a checkout is followed, and how often the plan is asked for.
const CHECKOUT_WAIT: Duration = Duration::from_secs(15 * 60);
const CHECKOUT_POLL: Duration = Duration::from_secs(3);

/// Ends a wait early. A clone ends the same one.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The sign-ins a cloud machine offers, each the agent's own login.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignInAgent {
    Claude,
    Codex,
    Gh,
    Grok,
    Fx,
    Pi,
    Omp,
    Opencode,
    Antigravity,
}

/// The ones always listed; the other agents are added (Add agent).
pub const SIGN_IN_AGENTS: [SignInAgent; 3] = [SignInAgent::Claude, SignInAgent::Codex, SignInAgent::Gh];

impl SignInAgent {
    pub const ALL: [SignInAgent; 9] = [
        SignInAgent::Claude,
        SignInAgent::Codex,
        SignInAgent::Gh,
        SignInAgent::Grok,
        SignInAgent::Fx,
        SignInAgent::Pi,
        SignInAgent::Omp,
        SignInAgent::Opencode,
        SignInAgent::Antigravity,
    ];

    /// The agent it is for, gh being none.
    pub fn harness(self) -> Option<Harness> {
        Some(match self {
            SignInAgent::Claude => Harness::ClaudeCode,
            SignInAgent::Codex => Harness::Codex,
            SignInAgent::Gh => return None,
            SignInAgent::Grok => Harness::Grok,
            SignInAgent::Fx => Harness::Fx,
            SignInAgent::Pi => Harness::Pi,
            SignInAgent::Omp => Harness::Omp,
            SignInAgent::Opencode => Harness::OpenCode,
            SignInAgent::Antigravity => Harness::Antigravity,
        })
    }

    /// The sign-in an agent is signed in through. `None` for an added ACP
    /// agent, which signs in its own way.
    pub fn of(harness: Harness) -> Option<SignInAgent> {
        SignInAgent::ALL.into_iter().find(|a| a.harness() == Some(harness))
    }

    /// Its agent's own name, as the picker has it.
    pub fn label(self) -> &'static str {
        match self {
            SignInAgent::Claude => "Claude Code",
            SignInAgent::Codex => "Codex",
            SignInAgent::Gh => "GitHub",
            // xAI's own name for the CLI; "grok" is the chat assistant.
            SignInAgent::Grok => "Grok Build",
            SignInAgent::Fx => "fx",
            SignInAgent::Pi => "pi",
            SignInAgent::Omp => "omp",
            SignInAgent::Opencode => "OpenCode",
            SignInAgent::Antigravity => "Antigravity",
        }
    }
}

/// Who each agent on a machine is signed in as; absent where signed out.
pub type MachineSignIns = BTreeMap<SignInAgent, String>;

/// A login under way: its page, and the code to type there for a device flow.
/// Claude's code comes back the other way, through [`Cloud::agent_login_finish`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AgentLogin {
    pub url: String,
    pub code: Option<String>,
}

/// What became of a bot on the server it left.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BotLeft {
    /// Kept for its unsettled tasks, routines paused; else deleted.
    pub kept: bool,
    pub tasks: u32,
}

/// Each server's sign-ins as last read in full.
const KEPT: &str = "dray.cloudSignIns";
/// Each machine's as saved, so one that can't be read costs no other its own.
type Kept = BTreeMap<String, Value>;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Account {
    label: String,
    state: String,
    detail: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct AgentAccounts {
    harness: String,
    accounts: Vec<Account>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct TrackerAccount {
    user_name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Integrations {
    github: Option<TrackerAccount>,
}

#[derive(Deserialize)]
struct Checkout {
    url: Option<String>,
}

#[derive(Deserialize)]
struct Exported {
    path: String,
}

impl Cloud {
    /// The reader's Cloud for bots as last read.
    pub fn cloud_bots(&self) -> CloudBotsState {
        self.state().bots.clone()
    }

    /// Reads it again, for a page that has just come up.
    pub fn want_bots(&self) {
        self.run(self.refresh_cloud_bots().map(drop));
    }

    pub fn refresh_cloud_bots(&self) -> BoxFuture<'static, Option<Arc<CloudBots>>> {
        let read = self.site::<CloudBots>("GET", "bots", Value::Null);
        let cloud = self.clone();
        async move {
            let read = read.await.map(Arc::new);
            {
                let now = &mut cloud.state().bots;
                now.error = read.as_ref().err().map(|e| e.text.clone());
                if let Ok(bots) = &read {
                    now.bots = Some(bots.clone());
                }
            }
            cloud.changed();
            read.ok()
        }
        .boxed()
    }

    /// Opens the plan's checkout in the browser, then reads the account until the
    /// plan shows, for up to 15 minutes. Answers whether it did.
    pub fn subscribe(&self, cancel: Cancel) -> Answer<bool> {
        let checkout = self.site::<Checkout>("POST", "bots/checkout", Value::Null);
        let cloud = self.clone();
        async move {
            if let Some(url) = checkout.await?.url {
                cloud.host().open_url(&url).await.map_err(Error::new)?;
            }
            let deadline = Instant::now() + CHECKOUT_WAIT;
            while Instant::now() < deadline && !cancel.cancelled() {
                let bots = cloud.refresh_cloud_bots().await;
                if bots.is_some_and(|b| b.plan.is_some()) {
                    return Ok(true);
                }
                cloud.sleep(CHECKOUT_POLL).await;
            }
            Ok(false)
        }
        .boxed()
    }

    /// More hours: a checkout for `dollars` of credit, spent once the plan's are used.
    pub fn buy_hours(&self, dollars: f64) -> Answer<()> {
        self.open_checkout("bots/credits", json!({ "dollars": dollars }))
    }

    /// The billing portal: cancel the plan, change the card.
    pub fn manage_bots(&self) -> Answer<()> {
        self.open_checkout("bots/manage", Value::Null)
    }

    fn open_checkout(&self, path: &str, body: Value) -> Answer<()> {
        let made = self.site::<Checkout>("POST", path, body);
        let cloud = self.clone();
        async move {
            if let Some(url) = made.await?.url {
                cloud.host().open_url(&url).await.map_err(Error::new)?;
            }
            Ok(())
        }
        .boxed()
    }

    /// The machine the reader's cloud bots share, made the first time and woken
    /// after: its server id once connected.
    pub fn start_bot_machine(&self) -> Answer<String> {
        let args = json!({ "repo": null, "org": null, "size": null, "kind": "bot", "task": null });
        self.invoke(LOCAL, "start_cloud_machine", args).boxed()
    }

    /// Starts an agent's own login on `server`.
    pub fn agent_login_start(&self, server: &str, agent: SignInAgent) -> Answer<AgentLogin> {
        self.invoke_newer(server, "agent_login_start", json!({ "agent": agent }))
            .boxed()
    }

    pub fn agent_login_finish(&self, server: &str, code: &str) -> Answer<()> {
        self.invoke_newer::<Value>(server, "agent_login_finish", json!({ "code": code }))
            .map(|r| r.map(drop))
            .boxed()
    }

    /// Answers once the login ends, and whether it signed in.
    pub fn agent_login_wait(&self, server: &str) -> Answer<bool> {
        self.invoke_newer(server, "agent_login_wait", json!({})).boxed()
    }

    pub fn agent_login_cancel(&self, server: &str) {
        self.tell(server, "agent_login_cancel", json!({}));
    }

    /// `server`'s sign-ins as last read in full, kept across launches: a machine
    /// asleep answers nothing, and is no less signed in for it.
    pub fn kept_sign_ins(&self, server: &str) -> Option<MachineSignIns> {
        let kept: Kept = self.saved(KEPT)?;
        // React saves a signed-out agent as null, and a newer build may name one
        // this one can't.
        let named = kept.get(server)?.as_object()?.iter().filter_map(|(agent, who)| {
            let agent = serde_json::from_value(json!(agent)).ok()?;
            Some((agent, who.as_str()?.to_string()))
        });
        Some(named.collect())
    }

    /// Who each agent on `server` is signed in as. A read that fails answers
    /// what was last read in full, where there is one.
    pub fn signed_in(&self, server: &str) -> BoxFuture<'static, MachineSignIns> {
        let accounts = self.invoke::<Vec<AgentAccounts>>(server, "agent_accounts", json!({ "cwd": "" }));
        let integrations = self.invoke::<Integrations>(server, "get_integrations", json!({}));
        let (cloud, server) = (self.clone(), server.to_string());
        async move {
            let (accounts, integrations) = join(accounts, integrations).await;
            let failed = accounts.is_err() || integrations.is_err();
            let accounts = accounts.unwrap_or_default();
            let mut read = MachineSignIns::new();
            if let Some(github) = integrations.unwrap_or_default().github {
                read.insert(SignInAgent::Gh, github.user_name);
            }
            for agent in SignInAgent::ALL {
                let Some(harness) = agent.harness() else { continue };
                let held = accounts.iter().find(|a| a.harness == harness.wire_name());
                let account = held.and_then(|a| a.accounts.iter().find(|a| a.state == "logged_in"));
                if let Some(account) = account {
                    let who = account.detail.clone().unwrap_or_else(|| account.label.clone());
                    read.insert(agent, who);
                }
            }
            if failed {
                return cloud.kept_sign_ins(&server).unwrap_or(read);
            }
            cloud.edit(KEPT, |kept: &mut Kept| {
                kept.insert(server, json!(read));
            });
            read
        }
        .boxed()
    }

    /// Moves `bot` from its server to `to`: packed there, carried by this app,
    /// made anew on `to`. The old one is deleted where it has no unsettled task,
    /// and otherwise stays for them with its routines paused.
    pub fn move_bot(&self, bot: &str, from: &str, to: &str) -> Answer<(Bot, BotLeft)> {
        // Both ends do work, so a sleeping cloud machine on either is woken first.
        let woken = try_join(self.wake_if_asleep(from), self.wake_if_asleep(to));
        let (cloud, bot, from, to) = (self.clone(), bot.to_string(), from.to_string(), to.to_string());
        async move {
            woken.await?;
            let packed: Exported = cloud.invoke_newer(&from, "export_bot", json!({ "id": bot })).await?;
            let forget = |server: &str, path: &str| cloud.tell(server, "drop_bot_export", json!({ "path": path }));
            let args = json!({ "from": from, "to": to, "path": packed.path });
            let landed: Result<String, Error> = cloud.invoke(LOCAL, "carry_bot", args).await;
            let landed = landed.inspect_err(|_| forget(&from, &packed.path))?;
            let made: Result<Bot, Error> = cloud.invoke_newer(&to, "import_bot", json!({ "path": landed })).await;
            let made = made.inspect_err(|_| {
                forget(&to, &landed);
                forget(&from, &packed.path);
            })?;
            let left = json!({ "id": bot, "export": packed.path });
            let left = cloud.invoke_newer(&from, "leave_bot", left).await?;
            Ok((made, left))
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, server, settle};

    #[test]
    fn each_sign_in_names_its_agent() {
        for agent in SignInAgent::ALL {
            assert_eq!(
                agent.harness().and_then(SignInAgent::of),
                agent.harness().map(|_| agent)
            );
        }
        assert_eq!(SignInAgent::of(Harness::Acp("goose")), None);
        assert_eq!(json!(SignInAgent::Opencode), json!("opencode"));
        let always = SIGN_IN_AGENTS.map(SignInAgent::label);
        assert_eq!(always, ["Claude Code", "Codex", "GitHub"]);
    }

    fn signed_in_machine() -> Fake {
        let fake = Fake::new();
        fake.on("agent_accounts", |_, _| {
            Ok(json!([
                { "harness": "claude_code", "accounts": [{ "label": "Claude", "state": "logged_in", "detail": "a@b.dev" }] },
                { "harness": "codex", "accounts": [{ "label": "Codex", "state": "logged_out", "detail": null }] },
                { "harness": "fx", "accounts": [{ "label": "Gateway", "state": "logged_in", "detail": null }] },
            ]))
        });
        fake.on("get_integrations", |_, _| {
            Ok(json!({ "github": { "userName": "octocat" } }))
        });
        fake
    }

    #[tokio::test]
    async fn a_machine_asleep_answers_what_was_last_read_in_full() {
        let fake = signed_in_machine();
        let read = fake.cloud().signed_in("m1").await;
        let who = |a| read.get(&a).map(String::as_str);
        assert_eq!(who(SignInAgent::Claude), Some("a@b.dev"));
        assert_eq!(who(SignInAgent::Codex), None);
        assert_eq!(who(SignInAgent::Fx), Some("Gateway"));
        assert_eq!(who(SignInAgent::Gh), Some("octocat"));

        fake.on("agent_accounts", |_, _| Err("not connected".into()));
        let next = fake.cloud();
        assert_eq!(next.signed_in("m1").await, read);
        // One never read in full says what little it did answer.
        let half = next.signed_in("m2").await;
        assert_eq!(half.keys().collect::<Vec<_>>(), [&SignInAgent::Gh]);
        assert_eq!(next.kept_sign_ins("m2"), None);
    }

    #[tokio::test]
    async fn an_entry_this_build_cannot_read_costs_no_other_its_own() {
        let fake = signed_in_machine();
        let cloud = fake.cloud();
        let mac = json!({ "claude": "a@b.dev", "grok": null, "newer": "x" });
        cloud.edit(KEPT, |kept: &mut Kept| {
            kept.insert("mac".into(), mac.clone());
        });
        let only = MachineSignIns::from([(SignInAgent::Claude, "a@b.dev".to_string())]);
        assert_eq!(cloud.kept_sign_ins("mac"), Some(only));
        cloud.signed_in("m1").await;
        assert!(cloud.kept_sign_ins("m1").is_some());
        assert_eq!(cloud.saved::<Kept>(KEPT).unwrap()["mac"], mac, "kept as it was");
    }

    fn movable() -> (Fake, Cloud) {
        let fake = Fake::new();
        let cloud = fake.cloud();
        cloud.set_servers(vec![server(
            "m1",
            json!({ "cloud": true, "boat": { "phase": "stopped" } }),
        )]);
        fake.on("resume_boat", |_, _| Ok(Value::Null));
        fake.on("export_bot", |_, _| Ok(json!({ "path": "/a/bot.zip", "bytes": 9 })));
        fake.on("carry_bot", |_, _| Ok(json!("/b/bot.zip")));
        fake.on("import_bot", |_, _| {
            Ok(json!({ "id": "new", "name": "Dev", "path": "/bots/dev", "created": "2026-01-01T00:00:00Z" }))
        });
        fake.on("leave_bot", |_, _| Ok(json!({ "kept": true, "tasks": 2 })));
        (fake, cloud)
    }

    #[tokio::test]
    async fn a_bot_is_packed_carried_made_anew_and_leaves() {
        let (fake, cloud) = movable();
        let (made, left) = cloud.move_bot("b", LOCAL, "m1").await.unwrap();
        assert_eq!((made.id.as_str(), left.kept, left.tasks), ("new", true, 2));
        assert_eq!(fake.calls("resume_boat"), [(LOCAL.into(), json!({ "id": "m1" }))]);
        assert_eq!(
            fake.calls("carry_bot"),
            [(LOCAL.into(), json!({ "from": LOCAL, "to": "m1", "path": "/a/bot.zip" }))]
        );
        assert_eq!(
            fake.calls("import_bot"),
            [("m1".into(), json!({ "path": "/b/bot.zip" }))]
        );
        assert_eq!(
            fake.calls("leave_bot"),
            [(LOCAL.into(), json!({ "id": "b", "export": "/a/bot.zip" }))]
        );
        assert!(fake.calls("drop_bot_export").is_empty());
    }

    #[tokio::test]
    async fn a_move_that_fails_leaves_no_copy_behind_and_the_bot_where_it_was() {
        let (fake, cloud) = movable();
        fake.on("import_bot", |_, _| Err("no room".into()));
        assert_eq!(
            cloud.move_bot("b", LOCAL, "m1").await.unwrap_err(),
            Error::new("no room")
        );
        let there = ("m1".to_string(), json!({ "path": "/b/bot.zip" }));
        let here = (LOCAL.to_string(), json!({ "path": "/a/bot.zip" }));
        assert_eq!(fake.calls("drop_bot_export"), [there, here.clone()]);

        let (fake, cloud) = movable();
        fake.on("carry_bot", |_, _| Err("the link dropped".into()));
        assert!(cloud.move_bot("b", LOCAL, "m1").await.is_err());
        assert_eq!(fake.calls("drop_bot_export"), [here]);
        assert!(fake.calls("leave_bot").is_empty());
    }

    fn till(polls: usize) -> (Fake, Cloud) {
        let fake = Fake::new();
        let read = std::sync::atomic::AtomicUsize::new(0);
        fake.on("cloud_api", move |_, args| {
            if args["path"] == "bots/checkout" {
                return Ok(json!({ "url": "https://pay.example" }));
            }
            let bought = read.fetch_add(1, Ordering::Relaxed) >= polls;
            Ok(json!({ "payments": true, "plan": bought.then(|| json!({ "name": "Bots" })) }))
        });
        let cloud = fake.cloud();
        (fake, cloud)
    }

    #[tokio::test(start_paused = true)]
    async fn a_checkout_is_followed_until_its_plan_shows() {
        let (fake, cloud) = till(3);
        let from = Instant::now();
        assert_eq!(cloud.subscribe(Cancel::default()).await, Ok(true));
        assert_eq!(from.elapsed(), Duration::from_secs(9));
        assert_eq!(fake.opened(), ["https://pay.example"]);
        assert_eq!(cloud.cloud_bots().bots.unwrap().plan.as_ref().unwrap().name, "Bots");
    }

    #[tokio::test(start_paused = true)]
    async fn a_checkout_nobody_finishes_is_given_up() {
        let (_, cloud) = till(usize::MAX);
        let from = Instant::now();
        assert_eq!(cloud.subscribe(Cancel::default()).await, Ok(false));
        assert_eq!(from.elapsed(), CHECKOUT_WAIT);

        let cancel = Cancel::default();
        let following = tokio::spawn(cloud.subscribe(cancel.clone()));
        settle().await;
        cancel.cancel();
        let from = Instant::now();
        assert_eq!(following.await.unwrap(), Ok(false));
        assert_eq!(from.elapsed(), CHECKOUT_POLL);
    }

    #[tokio::test]
    async fn a_failed_read_keeps_the_plan_on_the_page() {
        let (fake, cloud) = till(0);
        cloud.refresh_cloud_bots().await;
        fake.on("cloud_api", |_, _| Err("signed_out".into()));
        assert!(cloud.refresh_cloud_bots().await.is_none());
        let now = cloud.cloud_bots();
        assert_eq!(now.error.as_deref(), Some("signed_out"));
        assert!(now.bots.is_some());
    }
}

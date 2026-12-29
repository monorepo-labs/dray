//! Bring your own sandbox (#1861): a new task in a project picked for a sandbox
//! account gets a sandbox of its own there — Boat, Instabox, Agent37, E2B or a
//! plugin's — made by the server holding that account's key: This Mac, or one
//! Settings › Sandboxes keeps it on. The machine is a server marked `cloud` like
//! a Cloud task's, so it is kept, woken and dropped the same way; one another
//! server made is reached through that server (#1957).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use dray_core::projects::Project;
use futures::FutureExt;
use futures::future::{BoxFuture, Shared, join_all};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::place::{clone_on, drop_machine, project_key};
use crate::{
    BoatTarget, Cloud, Error, LOCAL, PlaceIo, ServerStatus, boat_asleep, github_slug, is_unknown_command, since,
};

/// The built-in providers, in the order Settings and the composer draw them.
/// Any other is an installed plugin's id (#2247).
pub const PROVIDERS: [&str; 4] = ["boat", "instabox", "agent37", "e2b"];

const LABELS: [&str; 4] = ["Boat", "Instabox", "Agent37", "E2B"];

/// The words a machine pick already means, which no plugin may take.
const RESERVED: [&str; 7] = ["cloud", "here", "local", "plugin", "sandbox", "this", "none"];

/// Which projects send new tasks to the first Boat account, by project key; and
/// to any other account, by project key, apart, so an app from before the others
/// reads its Boat picks as it left them.
const PICKS: &str = "dray.boatPicks";
const OTHER_PICKS: &str = "dray.sandboxPicks";

/// How long a machine another server made may take to be relayed here: its share
/// list moving, then the relay's first welcome.
const RELAY_WAIT: Duration = Duration::from_secs(90);

/// How long This Mac's own connection to a machine it was just handed may take
/// to come up before the machine is woken instead.
const DIAL_WAIT: Duration = Duration::from_secs(5);

/// What Settings shows of a server's connection to a provider account. Never the key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoatAccount {
    pub connected: bool,
    /// Who the provider says the key belongs to, where it says.
    pub login: Option<String>,
    /// The org the key acts in, where the provider names one.
    pub org: Option<String>,
    /// Why the saved key no longer works, where it doesn't.
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoatSize {
    pub id: String,
    pub name: String,
    pub vcpu: u32,
    pub memory_gb: u32,
}

/// The sizes an account's plan starts, and the one new tasks get.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoatSizes {
    pub sizes: Vec<BoatSize>,
    pub picked: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SandboxPlugin {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub key_url: Option<String>,
    pub version: Option<String>,
    pub commands: Vec<String>,
    /// The marketplace commit it was installed from, which Settings compares
    /// with the listing's to offer an update.
    pub listed: Option<String>,
}

/// A plugin by id across servers. It is a server's own, so its key can be kept
/// only on one holding it, and two servers can hold different commits of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledPlugin {
    pub plugin: SandboxPlugin,
    /// Each server's own copy, the first asked first.
    pub copies: Vec<(String, SandboxPlugin)>,
}

impl InstalledPlugin {
    pub fn servers(&self) -> impl Iterator<Item = &str> {
        self.copies.iter().map(|(server, _)| server.as_str())
    }

    pub fn copy_on(&self, server: &str) -> Option<&SandboxPlugin> {
        self.copies.iter().find(|(s, _)| s == server).map(|(_, copy)| copy)
    }
}

/// One account a server here holds a key for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedSandbox {
    /// What every `boat_*` call's `provider` takes: the provider's own for its
    /// first account, as every key from before several were kept is, else
    /// `boat-1a2b3c4d`.
    pub id: String,
    pub provider: String,
    pub account: BoatAccount,
    /// The server whose key it is: where its tasks start and its sizes live.
    pub key: String,
}

/// An account as one server lists it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SandboxAccount {
    id: String,
    provider: String,
    account: BoatAccount,
}

/// Every connected account, in provider order.
pub type SandboxList = Arc<Vec<ConnectedSandbox>>;

/// A find under way, which every caller of it shares.
pub type Finding = Shared<BoxFuture<'static, SandboxList>>;

#[derive(Default)]
pub(crate) struct Sandboxes {
    wanted: bool,
    /// The servers last asked, so a list that moved nothing asks no one.
    asked: Vec<String>,
    /// This Mac has once said which accounts it holds, or that it is too old to.
    local_answered: bool,
    /// The servers have been asked once, so a page can tell none from not yet.
    read: bool,
    list: SandboxList,
    plugins: Arc<Vec<InstalledPlugin>>,
    held_on: HashMap<String, Vec<String>>,
    sizes: BTreeMap<String, BoatSizes>,
    finding: Option<Finding>,
    following: Option<Finding>,
}

/// Whether `id` is an account's: a built-in's or a plugin's, lowercase letters
/// and digits, never `-`, which splits the slot off.
pub fn is_sandbox_id(id: &str) -> bool {
    let (provider, slot) = match id.split_once('-') {
        Some((provider, slot)) => (provider, Some(slot)),
        None => (id, None),
    };
    let hex = |s: &str| s.len() == 8 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (2..=32).contains(&provider.len())
        && provider.starts_with(|c: char| c.is_ascii_lowercase())
        && provider.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && slot.is_none_or(hex)
        && !RESERVED.contains(&provider)
}

/// The provider account `id` is on.
pub fn provider_of(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}

/// Whether `provider` is an installed plugin's rather than one Dray ships.
pub fn is_plugin(provider: &str) -> bool {
    !PROVIDERS.contains(&provider)
}

fn server_key(id: &str) -> String {
    match id {
        "boat" => "dray.boatServer".into(),
        id => format!("dray.sandboxServer.{id}"),
    }
}

impl Cloud {
    /// Finds every connected account, and again whenever the servers that can be
    /// asked change: the list loads after launch, and one holding a key may
    /// connect late or come back.
    pub fn want_sandboxes(&self) {
        if !std::mem::replace(&mut self.state().sandboxes.wanted, true) {
            self.ask_moved_servers();
        }
    }

    pub(crate) fn ask_moved_servers(&self) {
        let now = self.key_candidates();
        {
            let sandboxes = &mut self.state().sandboxes;
            if !sandboxes.wanted || sandboxes.asked == now {
                return;
            }
            sandboxes.asked = now;
        }
        drop(self.refresh_sandboxes());
    }

    /// This Mac's server came up. This app owns none and may open long before
    /// there is one, so what it has not answered yet is asked for again: after a
    /// find still running too, since that one's first calls may have given up.
    pub fn connected(&self) {
        let missed = {
            let s = &self.state().sandboxes;
            s.wanted && !s.local_answered
        };
        if missed {
            drop(self.refresh_sandboxes());
        }
    }

    /// `dray plugin add` and `rm` change a server's plugins behind the app.
    pub(crate) fn plugins_changed(&self) {
        let wanted = self.state().sandboxes.wanted;
        if wanted {
            drop(self.refresh_sandboxes());
        }
    }

    /// A call naming account `id`, refused on a server too old to act on it: one
    /// from before the other providers reads no `provider` and acts on Boat, one
    /// from before several accounts refuses an account's id. The first Boat
    /// account's calls send none, as every app before did.
    pub(crate) fn call_for<T: DeserializeOwned + Send + 'static>(
        &self,
        id: &str,
        cmd: &str,
        mut args: Value,
        server: &str,
    ) -> BoxFuture<'static, Result<T, Error>> {
        if id != "boat" {
            let several = is_sandbox_id(id) && id.contains('-');
            let since = if several {
                since::SANDBOX_ACCOUNTS
            } else {
                since::SANDBOXES
            };
            if server != LOCAL && self.server_older_than(server, since) {
                return futures::future::ready(Err(self.too_old(server))).boxed();
            }
            args["provider"] = id.into();
        }
        self.invoke_newer(server, cmd, args).boxed()
    }

    /// The servers that could hold a key and can be asked now: This Mac and
    /// every server added here, never a task's machine.
    fn key_candidates(&self) -> Vec<String> {
        let remotes = self.servers().into_iter();
        let remotes = remotes.filter(|s| s.on && !s.cloud && s.via.is_none() && s.status == ServerStatus::Connected);
        std::iter::once(LOCAL.to_string())
            .chain(remotes.map(|s| s.id))
            .collect()
    }

    /// The accounts one server holds keys for. A server from before several
    /// accounts is asked for each provider's one, as before.
    async fn accounts_on(&self, server: &str) -> Vec<SandboxAccount> {
        if server == LOCAL || !self.server_older_than(server, since::SANDBOX_ACCOUNTS) {
            let found = self.invoke_newer::<Vec<SandboxAccount>>(server, "sandbox_accounts", json!({}));
            let found = found.await;
            if server == LOCAL {
                let answered = found.as_ref().map_or_else(|e| e.too_old.is_some(), |_| true);
                self.state().sandboxes.local_answered = answered;
            }
            if let Ok(mut found) = found {
                found.retain(|a| is_sandbox_id(&a.id));
                return found;
            }
        }
        let reads = PROVIDERS.map(|p| self.call_for::<BoatAccount>(p, "boat_account", json!({}), server));
        let read = join_all(reads).await;
        let of = |(p, account): (&str, Result<BoatAccount, Error>)| SandboxAccount {
            id: p.into(),
            provider: p.into(),
            account: account.unwrap_or_default(),
        };
        let held = PROVIDERS.into_iter().zip(read).map(of);
        held.filter(|a| a.account.connected).collect()
    }

    /// Finds every connected account again, after a connect, a remove or a
    /// server coming up. Callers while one runs share the one after it, since it
    /// may have asked before the change they came for.
    pub fn refresh_sandboxes(&self) -> Finding {
        let cloud = self.clone();
        let find = {
            let sandboxes = &mut self.state().sandboxes;
            match (&sandboxes.finding, &sandboxes.following) {
                (Some(_), Some(following)) => return following.clone(),
                (Some(finding), None) => {
                    let before = finding.clone();
                    let find = async move {
                        before.await;
                        cloud.state().sandboxes.following = None;
                        cloud.refresh_sandboxes().await
                    };
                    let find = find.boxed().shared();
                    sandboxes.following = Some(find.clone());
                    find
                }
                (None, _) => {
                    let find = async move {
                        let list = cloud.find_sandboxes().await;
                        cloud.state().sandboxes.finding = None;
                        list
                    };
                    let find = find.boxed().shared();
                    sandboxes.finding = Some(find.clone());
                    find
                }
            }
        };
        self.run(find.clone().map(drop));
        find
    }

    async fn find_sandboxes(&self) -> SandboxList {
        let candidates = self.key_candidates();
        let accounts = join_all(candidates.iter().map(|server| self.accounts_on(server)));
        // A server from before plugins answers `unknown command`: none there.
        let plugins = candidates
            .iter()
            .map(|server| self.invoke::<Vec<SandboxPlugin>>(server, "sandbox_plugins", json!({})));
        let (held, installed) = futures::join!(accounts, join_all(plugins));

        let mut by_id: BTreeMap<String, InstalledPlugin> = BTreeMap::new();
        for (server, plugins) in candidates.iter().zip(installed) {
            for plugin in plugins.unwrap_or_default() {
                let seen = by_id.entry(plugin.id.clone()).or_insert_with(|| InstalledPlugin {
                    plugin: plugin.clone(),
                    copies: Vec::new(),
                });
                seen.copies.push((server.clone(), plugin));
            }
        }

        let mut held_on: HashMap<String, Vec<String>> = HashMap::new();
        let mut found: Vec<ConnectedSandbox> = Vec::new();
        for (server, accounts) in candidates.iter().zip(held) {
            let providers = held_on.entry(server.clone()).or_default();
            for SandboxAccount { id, provider, account } in accounts {
                if !providers.contains(&provider) {
                    providers.push(provider.clone());
                }
                let kept_on = self.boat_server(&id);
                let next = ConnectedSandbox {
                    id,
                    provider,
                    account,
                    key: server.clone(),
                };
                // Where two servers hold one id, the one Settings keeps it on
                // wins, else the first asked.
                match found.iter_mut().find(|s| s.id == next.id) {
                    None => found.push(next),
                    Some(had) if had.key != kept_on && next.key == kept_on => *had = next,
                    Some(_) => {}
                }
            }
        }
        let rank = |s: &ConnectedSandbox| {
            let order = PROVIDERS.iter().position(|p| *p == s.provider);
            (order.unwrap_or(PROVIDERS.len()), s.id != s.provider)
        };
        found.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.id.cmp(&b.id)));
        let list = Arc::new(found);
        {
            let sandboxes = &mut self.state().sandboxes;
            sandboxes.plugins = Arc::new(by_id.into_values().collect());
            sandboxes.held_on = held_on;
            sandboxes.list = list.clone();
            sandboxes.read = true;
        }
        self.changed();
        for s in list.iter() {
            self.run(self.refresh_boat_sizes(&s.id));
        }
        list
    }

    /// Every connected account, for Settings and the composer's machine picker.
    pub fn sandboxes(&self) -> SandboxList {
        self.state().sandboxes.list.clone()
    }

    /// Whether the servers have been asked, so none found can be told from not yet.
    pub fn sandboxes_read(&self) -> bool {
        self.state().sandboxes.read
    }

    /// The plugins installed on the servers here, by id.
    pub fn sandbox_plugins(&self) -> Arc<Vec<InstalledPlugin>> {
        self.state().sandboxes.plugins.clone()
    }

    pub fn plugin_of(&self, provider: &str) -> Option<InstalledPlugin> {
        self.sandbox_plugins().iter().find(|a| a.plugin.id == provider).cloned()
    }

    /// Every provider a server here can connect: the built-ins, then plugins by id.
    pub fn sandbox_providers(&self) -> Vec<String> {
        let plugins = self.sandbox_plugins();
        let built_in = PROVIDERS.into_iter().map(str::to_string);
        built_in.chain(plugins.iter().map(|a| a.plugin.id.clone())).collect()
    }

    /// The providers `server` itself holds a key for, never another server's,
    /// for a page about one server's plugins.
    pub fn providers_on(&self, server: &str) -> Vec<String> {
        self.state().sandboxes.held_on.get(server).cloned().unwrap_or_default()
    }

    pub fn provider_label(&self, provider: &str) -> String {
        match PROVIDERS.iter().position(|p| *p == provider) {
            Some(at) => LABELS[at].into(),
            None => self
                .plugin_of(provider)
                .map_or_else(|| provider.into(), |a| a.plugin.name),
        }
    }

    /// Account `id`'s connection as last found.
    pub fn boat_account(&self, id: &str) -> BoatAccount {
        self.connected_sandbox(id).map(|s| s.account).unwrap_or_default()
    }

    /// Account `id`'s connection after finding every account again.
    pub fn refresh_boat_account(&self, id: &str) -> BoxFuture<'static, BoatAccount> {
        let (found, id) = (self.refresh_sandboxes(), id.to_string());
        found
            .map(move |list| {
                let account = list.iter().find(|s| s.id == id).map(|s| s.account.clone());
                account.unwrap_or_default()
            })
            .boxed()
    }

    /// Connects `key` on `server` as an account of `provider`'s: a new one, or
    /// the one it was before a remove. Answers its id: the server names it, since
    /// only it knows every account it holds.
    pub fn add_sandbox(&self, provider: &str, server: &str, key: &str) -> BoxFuture<'static, Result<String, Error>> {
        if server != LOCAL && self.server_older_than(server, since::SANDBOX_ACCOUNTS) {
            return futures::future::ready(Err(self.too_old(server))).boxed();
        }
        let args = json!({ "key": key, "provider": provider });
        let added = self.invoke_newer::<SandboxAccount>(server, "sandbox_add", args);
        let cloud = self.clone();
        async move {
            let added = added.await?;
            drop(cloud.refresh_sandboxes());
            Ok(added.id)
        }
        .boxed()
    }

    fn connected_sandbox(&self, id: &str) -> Option<ConnectedSandbox> {
        let list = self.sandboxes();
        list.iter().find(|s| s.id == id && s.account.connected).cloned()
    }

    /// The server holding the key account `id`'s tasks start with.
    pub fn boat_key_server(&self, id: &str) -> String {
        self.connected_sandbox(id).map_or_else(|| LOCAL.into(), |s| s.key)
    }

    /// Reads account `id`'s sizes again: on connect, on the machine menu opening,
    /// after a start fails, since a refused size moves the saved one.
    pub fn refresh_boat_sizes(&self, id: &str) -> BoxFuture<'static, ()> {
        let Some(s) = self.connected_sandbox(id) else {
            return futures::future::ready(()).boxed();
        };
        let read = self.call_for::<BoatSizes>(&s.id, "boat_sizes", json!({}), &s.key);
        let cloud = self.clone();
        async move {
            // A read that failed leaves the last one standing.
            if let Ok(sizes) = read.await {
                cloud.state().sandboxes.sizes.insert(s.id, sizes);
            }
            cloud.changed();
        }
        .boxed()
    }

    /// The sizes account `id`'s plan starts and the one new tasks get. `None`
    /// before they are read, or from a server before sizes.
    pub fn boat_sizes(&self, id: &str) -> Option<BoatSizes> {
        self.state().sandboxes.sizes.get(id).cloned()
    }

    /// The size account `id`'s next task gets, kept by the key's server so its
    /// bots' tasks get it too.
    pub fn set_boat_size(&self, id: &str, size: &str) {
        if let Some(now) = self.state().sandboxes.sizes.get_mut(id) {
            now.picked = size.into();
        }
        self.changed();
        let server = self.boat_key_server(id);
        let set = self.call_for::<Value>(id, "boat_set_size", json!({ "size": size }), &server);
        let (cloud, id) = (self.clone(), id.to_string());
        self.run(async move {
            if set.await.is_err() {
                cloud.refresh_boat_sizes(&id).await;
            }
        });
    }

    /// What each account is called: its org, else who the key is, else its
    /// provider; a second account answering the same is numbered.
    pub fn sandbox_names(&self, all: &[ConnectedSandbox]) -> HashMap<String, String> {
        let mut seen: HashMap<(String, String), usize> = HashMap::new();
        let name = |s: &ConnectedSandbox| {
            let who = s.account.org.clone().or_else(|| s.account.login.clone());
            let base = who.unwrap_or_else(|| self.provider_label(&s.provider));
            let n = seen.entry((s.provider.clone(), base.clone())).or_default();
            *n += 1;
            let name = if *n == 1 { base } else { format!("{base} {n}") };
            (s.id.clone(), name)
        };
        all.iter().map(name).collect()
    }

    /// How the composer names account `id`: its provider, with the account's own
    /// name only where two accounts share that provider ("Boat · Acme").
    pub fn sandbox_label(&self, id: &str) -> String {
        self.sandbox_label_among(id, &self.sandboxes())
    }

    fn sandbox_label_among(&self, id: &str, all: &[ConnectedSandbox]) -> String {
        let provider = provider_of(id);
        let label = self.provider_label(provider);
        if all.iter().filter(|s| s.provider == provider).count() < 2 {
            return label;
        }
        let name = self.sandbox_names(all).remove(id);
        format!("{label} · {}", name.unwrap_or_else(|| label.clone()))
    }

    fn other_picks(&self) -> BTreeMap<String, String> {
        self.saved(OTHER_PICKS).unwrap_or_default()
    }

    fn boat_picks(&self) -> Vec<String> {
        self.saved(PICKS).unwrap_or_default()
    }

    /// The account a project's new tasks go to, or `None` for none.
    pub fn sandbox_picked(&self, key: &str) -> Option<String> {
        if self.boat_picks().iter().any(|k| k == key) {
            return Some("boat".into());
        }
        self.other_picks().remove(key).filter(|id| is_sandbox_id(id))
    }

    pub fn boat_picked(&self, key: &str) -> bool {
        self.sandbox_picked(key).as_deref() == Some("boat")
    }

    /// Picks account `id` for a project's new tasks, or none. Every account and
    /// Cloud are one choice of where a task runs, so picking one drops the rest.
    pub fn set_sandbox_pick(&self, key: &str, id: Option<&str>) {
        if id.is_some() {
            self.set_cloud_pick(key, false);
        }
        if self.sandbox_picked(key).as_deref() == id {
            return;
        }
        self.edit(PICKS, |picks: &mut Vec<String>| {
            picks.retain(|k| k != key);
            if id == Some("boat") {
                picks.push(key.into());
            }
        });
        self.edit(OTHER_PICKS, |others: &mut BTreeMap<String, String>| {
            others.remove(key);
            if let Some(id) = id.filter(|id| *id != "boat") {
                others.insert(key.into(), id.into());
            }
        });
        self.changed();
    }

    pub fn set_boat_pick(&self, key: &str, on: bool) {
        if on {
            self.set_sandbox_pick(key, Some("boat"));
        } else if self.boat_picked(key) {
            self.set_sandbox_pick(key, None);
        }
    }

    /// The account a new task in `path` gets a machine of its own on: picked for
    /// its project, on GitHub, and connected on a server here. `None` where it
    /// starts elsewhere.
    pub fn sandbox_of(&self, projects: &[Project], path: Option<&str>) -> Option<String> {
        let project = projects.iter().find(|p| Some(p.path.as_str()) == path)?;
        github_slug(project.remote.as_deref())?;
        let id = self.sandbox_picked(project_key(project))?;
        self.connected_sandbox(&id).map(|s| s.id)
    }

    pub fn on_boat(&self, projects: &[Project], path: Option<&str>) -> bool {
        self.sandbox_of(projects, path).is_some()
    }

    /// The machine a new task in `path` would start on its account, or `None`
    /// where it starts elsewhere.
    pub fn boat_target(&self, projects: &[Project], path: Option<&str>) -> Option<BoatTarget> {
        let id = self.sandbox_of(projects, path)?;
        let project = projects.iter().find(|p| Some(p.path.as_str()) == path)?;
        Some(BoatTarget {
            cwd: project.path.clone(),
            remote: project.remote.clone()?,
            size: self.boat_sizes(&id).map(|s| s.picked),
            key: self.boat_key_server(&id),
            provider: id,
        })
    }

    /// Machine `id` of `parent`, once its relayed connection here is up.
    async fn relayed_machine(&self, parent: &str, id: &str) -> Result<String, Error> {
        let here = |cloud: &Cloud| {
            let mut servers = cloud.servers().into_iter();
            let machine = servers.find(|s| {
                s.via.as_deref() == Some(parent)
                    && s.via_machine.as_deref() == Some(id)
                    && s.status == ServerStatus::Connected
            });
            machine.map(|s| s.id)
        };
        let found = self.once_servers(here, RELAY_WAIT).await;
        found.ok_or_else(|| Error::new("its machine never answered here"))
    }

    /// Machine `id`, saved by `server`, as this app reaches it: relayed from a
    /// remote server, or for This Mac's own once the app has read the row and
    /// connected. A machine just handed over is up, and the connection to it
    /// comes up by itself: `resume_boat` would drop that one and dial again, so
    /// it is only for a machine that reads asleep, refused the dial, or never
    /// answered.
    pub fn machine_here(&self, server: &str, id: &str) -> BoxFuture<'static, Result<String, Error>> {
        let (cloud, server, id) = (self.clone(), server.to_string(), id.to_string());
        async move {
            if server != LOCAL {
                return cloud.relayed_machine(&server, &id).await;
            }
            let up = |cloud: &Cloud| {
                let row = cloud.server(&id)?;
                match row.status {
                    _ if boat_asleep(&row) => Some(false),
                    ServerStatus::Disconnected => Some(false),
                    ServerStatus::Connected => Some(true),
                    ServerStatus::Connecting => None,
                }
            };
            if cloud.once_servers(up, DIAL_WAIT).await == Some(true) {
                return Ok(id);
            }
            let mut tries = 0;
            loop {
                match cloud.resume_boat(&id).await {
                    Ok(()) => return Ok(id),
                    Err(e) if tries >= 20 || !e.text.contains("no such server") => return Err(e),
                    Err(_) => cloud.sleep(Duration::from_millis(500)).await,
                }
                tries += 1;
            }
        }
        .boxed()
    }

    /// Placement's calls for a task machine on account `account`.
    pub fn sandbox_io(&self, account: &str) -> Arc<dyn PlaceIo> {
        Arc::new(OnAccount {
            cloud: self.clone(),
            account: account.into(),
        })
    }

    /// The server Settings › Sandboxes holds account `id`'s key on: This Mac, or
    /// a server a bot lives on. Kept per app; a server since removed reads as This Mac.
    pub fn boat_server(&self, id: &str) -> String {
        self.saved(&server_key(id)).unwrap_or_else(|| LOCAL.into())
    }

    pub fn set_boat_server(&self, id: &str, server: &str) {
        self.save(&server_key(id), server);
        drop(self.refresh_sandboxes());
    }
}

struct OnAccount {
    cloud: Cloud,
    account: String,
}

impl PlaceIo for OnAccount {
    fn start(&self, slug: &str) -> BoxFuture<'static, Result<String, Error>> {
        let (cloud, account) = (self.cloud.clone(), self.account.clone());
        let server = cloud.boat_key_server(&account);
        // Before #1957 a server kept its Boat machines to itself: one made there
        // would never reach this app.
        if server != LOCAL && cloud.server_older_than(&server, since::BOAT_RELAY) {
            return futures::future::ready(Err(cloud.too_old(&server))).boxed();
        }
        let size = cloud.boat_sizes(&account).map(|s| s.picked);
        let args = json!({ "repo": slug, "size": size });
        let made = cloud.call_for::<String>(&account, "boat_start_machine", args, &server);
        async move {
            let id = match made.await {
                Ok(id) => id,
                Err(e) => {
                    cloud.run(cloud.refresh_boat_sizes(&account));
                    return Err(e);
                }
            };
            let here = cloud.machine_here(&server, &id).await;
            // This Mac's own stays in the server list for the reader to wake, but
            // where nothing here can wake one yet it would only cost money.
            let lost = |e: &Error| server != LOCAL || is_unknown_command(e);
            if here.as_ref().is_err_and(lost) {
                cloud.tell(&server, "boat_drop", json!({ "id": id }));
            }
            here
        }
        .boxed()
    }

    fn clone_repo(&self, server: &str, slug: &str) -> BoxFuture<'static, Result<Vec<Project>, Error>> {
        clone_on(&self.cloud, server, slug)
    }

    fn drop_machine(&self, server: &str) {
        drop_machine(&self.cloud, server);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, project, server, settle};

    fn accounts(ids: &[&str]) -> Value {
        let one = |id: &&str| json!({ "id": id, "provider": provider_of(id), "account": { "connected": true, "login": id, "org": null, "error": null } });
        ids.iter().map(one).collect()
    }

    fn ids(list: &[ConnectedSandbox]) -> Vec<&str> {
        list.iter().map(|s| s.id.as_str()).collect()
    }

    fn found(id: &str, org: Option<&str>, login: Option<&str>) -> ConnectedSandbox {
        ConnectedSandbox {
            id: id.into(),
            provider: provider_of(id).into(),
            account: BoatAccount {
                connected: true,
                login: login.map(str::to_string),
                org: org.map(str::to_string),
                error: None,
            },
            key: LOCAL.into(),
        }
    }

    #[tokio::test]
    async fn a_caller_arriving_while_an_older_read_runs_has_it_asked_again() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        fake.hold("sandbox_accounts");
        let before = cloud.refresh_sandboxes();
        settle().await;
        assert_eq!(fake.calls("sandbox_accounts").len(), 1);
        // A key added now is not in the answer already on its way.
        let after = [cloud.refresh_sandboxes(), cloud.refresh_sandboxes()];
        fake.answer("sandbox_accounts", Ok(json!([])));
        assert!(before.await.is_empty());
        settle().await;
        assert_eq!(fake.calls("sandbox_accounts").len(), 2);
        fake.answer("sandbox_accounts", Ok(accounts(&["instabox"])));
        for list in join_all(after).await {
            assert_eq!(ids(&list), ["instabox"]);
        }
        assert_eq!(fake.calls("sandbox_accounts").len(), 2);
    }

    #[test]
    fn one_pick_is_kept_per_project_boats_where_older_apps_read_it() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        let picked = || cloud.sandbox_picked("p");
        cloud.set_sandbox_pick("p", Some("instabox"));
        assert_eq!(picked().as_deref(), Some("instabox"));
        assert!(!cloud.boat_picked("p"));
        cloud.set_sandbox_pick("p", Some("boat"));
        assert_eq!(picked().as_deref(), Some("boat"));
        assert!(cloud.boat_picked("p"));
        assert_eq!(fake.saved("dray.boatPicks"), Some(json!(["p"])));
        assert_eq!(fake.saved("dray.sandboxPicks"), Some(json!({})));
        cloud.set_sandbox_pick("p", Some("e2b"));
        assert!(!cloud.boat_picked("p"));
        assert_eq!(picked().as_deref(), Some("e2b"));
        cloud.set_sandbox_pick("p", None);
        assert_eq!(picked(), None);
    }

    #[test]
    fn a_second_accounts_pick_is_kept_apart_from_boats_first() {
        let cloud = Fake::new().cloud();
        cloud.set_sandbox_pick("q", Some("boat-1a2b3c4d"));
        assert_eq!(cloud.sandbox_picked("q").as_deref(), Some("boat-1a2b3c4d"));
        assert!(!cloud.boat_picked("q"));
    }

    #[test]
    fn picking_an_account_takes_cloud_off() {
        let cloud = Fake::new().cloud();
        cloud.set_cloud_pick("p", true);
        cloud.set_boat_pick("p", true);
        assert!(!cloud.cloud_picked("p") && cloud.boat_picked("p"));
        cloud.set_boat_pick("p", false);
        assert!(!cloud.boat_picked("p"));
    }

    #[test]
    fn ids_read_with_the_first_spelled_as_its_provider() {
        for good in ["boat", "boat-1a2b3c4d", "cubicle", "cubicle-0000beef"] {
            assert!(is_sandbox_id(good), "{good}");
        }
        for bad in ["boat-1A2B3C4D", "cloud", "my-box", "cloud-1a2b3c4d", "x", "9box", ""] {
            assert!(!is_sandbox_id(bad), "{bad}");
        }
        assert_eq!(provider_of("agent37-0000beef"), "agent37");
        assert_eq!(provider_of("cubicle-0000beef"), "cubicle");
    }

    #[test]
    fn each_account_goes_by_its_org_else_login_else_provider_numbering_a_repeat() {
        let all = [
            found("boat", Some("Dray"), None),
            found("boat-1a2b3c4d", Some("Dray"), None),
            found("boat-0000beef", None, Some("me@x.dev")),
            found("e2b", None, None),
        ];
        let names = Fake::new().cloud().sandbox_names(&all);
        let named = all.each_ref().map(|s| names[&s.id].as_str());
        assert_eq!(named, ["Dray", "Dray 2", "me@x.dev", "E2B"]);
    }

    #[test]
    fn the_composer_names_the_account_only_where_two_share_a_provider() {
        let cloud = Fake::new().cloud();
        let all = [
            found("boat", Some("Dray"), None),
            found("boat-1a2b3c4d", Some("Acme"), None),
            found("instabox", Some("Dray"), None),
        ];
        let label = |id| cloud.sandbox_label_among(id, &all);
        assert_eq!(label("boat-1a2b3c4d"), "Boat · Acme");
        assert_eq!(label("boat"), "Boat · Dray");
        assert_eq!(label("instabox"), "Instabox");
    }

    /// Two servers and This Mac, each with keys and plugins of its own.
    fn fleet() -> (Fake, Cloud) {
        let fake = Fake::new();
        let cloud = fake.cloud();
        fake.on("sandbox_accounts", |server, _| {
            Ok(match server {
                LOCAL => accounts(&["e2b", "boat", "cloud"]),
                "vps" => accounts(&["cubicle-0000beef", "cubicle", "boat", "boat-1a2b3c4d"]),
                _ => return Err("unknown command sandbox_accounts".into()),
            })
        });
        fake.on("sandbox_plugins", |server, _| match server {
            "vps" => Ok(json!([{ "id": "cubicle", "name": "Cubicle", "kind": "sandbox", "listed": "abc" }])),
            _ => Err("unknown command sandbox_plugins".into()),
        });
        fake.on("boat_sizes", |_, _| Ok(json!({ "sizes": [], "picked": "large" })));
        cloud.set_servers(vec![
            server("vps", json!({ "release": "0.36.0" })),
            server("task", json!({ "cloud": true })),
            server("far", json!({ "via": "vps" })),
            server("off", json!({ "on": false })),
            server("down", json!({ "status": "disconnected" })),
        ]);
        (fake, cloud)
    }

    #[tokio::test]
    async fn accounts_come_from_every_server_that_could_hold_a_key() {
        let (fake, cloud) = fleet();
        assert!(!cloud.sandboxes_read() && fake.calls("sandbox_accounts").is_empty());
        cloud.want_sandboxes();
        settle().await;
        let asked: Vec<_> = fake.calls("sandbox_accounts").into_iter().map(|(s, _)| s).collect();
        assert_eq!(asked, [LOCAL, "vps"]);
        let list = cloud.sandboxes();
        assert_eq!(
            ids(&list),
            ["boat", "boat-1a2b3c4d", "e2b", "cubicle", "cubicle-0000beef"]
        );
        assert_eq!(cloud.boat_key_server("boat"), LOCAL, "the first asked holds it");
        assert_eq!(cloud.boat_key_server("boat-1a2b3c4d"), "vps");
        assert_eq!(cloud.providers_on("vps"), ["cubicle", "boat"]);
        assert_eq!(
            cloud.sandbox_providers(),
            ["boat", "instabox", "agent37", "e2b", "cubicle"]
        );
        assert_eq!(cloud.provider_label("cubicle"), "Cubicle");
        assert_eq!(
            cloud.plugin_of("cubicle").unwrap().servers().collect::<Vec<_>>(),
            ["vps"]
        );
        assert_eq!(cloud.boat_sizes("e2b").unwrap().picked, "large");
        // The first Boat account's calls name no provider, as before the others.
        let sizes = fake.calls("boat_sizes");
        assert!(sizes.contains(&(LOCAL.into(), json!({}))));
        assert!(sizes.contains(&("vps".into(), json!({ "provider": "boat-1a2b3c4d" }))));

        cloud.set_boat_server("boat", "vps");
        settle().await;
        assert_eq!(cloud.boat_key_server("boat"), "vps", "Settings keeps it there");
    }

    #[tokio::test]
    async fn a_list_that_moved_no_candidate_asks_no_one_again() {
        let (fake, cloud) = fleet();
        cloud.want_sandboxes();
        settle().await;
        let asked = || fake.calls("sandbox_accounts").len();
        assert_eq!(asked(), 2);
        cloud.set_servers(cloud.servers());
        settle().await;
        assert_eq!(asked(), 2);
        let mut servers = cloud.servers();
        servers[4].status = ServerStatus::Connected;
        cloud.set_servers(servers);
        settle().await;
        assert_eq!(asked(), 5, "one came up");
        cloud.event("vps", "plugins_changed", &Value::Null);
        settle().await;
        assert_eq!(asked(), 8);
    }

    #[tokio::test]
    async fn this_mac_is_asked_again_only_where_it_never_answered() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        fake.on("sandbox_accounts", |_, _| Err("no Dray server is running".into()));
        cloud.connected();
        assert!(fake.calls("sandbox_accounts").is_empty(), "nobody wanted them");
        cloud.want_sandboxes();
        settle().await;
        assert!(cloud.sandboxes().is_empty() && cloud.sandboxes_read());
        fake.on("sandbox_accounts", |_, _| Ok(accounts(&["boat"])));
        for _ in 0..2 {
            cloud.connected();
            settle().await;
            assert_eq!(fake.calls("sandbox_accounts").len(), 2);
        }
        assert_eq!(ids(&cloud.sandboxes()), ["boat"]);
    }

    #[tokio::test]
    async fn this_mac_coming_up_during_the_first_find_is_asked_once_that_ends() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        fake.hold("sandbox_accounts");
        cloud.want_sandboxes();
        settle().await;
        cloud.connected();
        // The first call gave up, and the ones after it found the server there.
        fake.on("boat_account", |_, _| Ok(json!({ "connected": true })));
        fake.answer("sandbox_accounts", Err("no Dray server is running".into()));
        settle().await;
        fake.answer("sandbox_accounts", Ok(accounts(&["boat", "boat-1a2b3c4d"])));
        settle().await;
        assert_eq!(ids(&cloud.sandboxes()), ["boat", "boat-1a2b3c4d"]);
        cloud.connected();
        settle().await;
        assert_eq!(fake.calls("sandbox_accounts").len(), 2);
    }

    #[tokio::test]
    async fn an_older_server_is_asked_what_it_knows_and_refused_the_rest() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        fake.on("sandbox_accounts", |_, _| Ok(json!([])));
        fake.on("boat_account", |_, args| {
            assert!(args["provider"].is_null(), "it would act on Boat instead");
            Ok(json!({ "connected": true, "login": "ada" }))
        });
        cloud.set_servers(vec![server("old", json!({ "name": "Old", "release": "0.29.0" }))]);
        let list = cloud.refresh_sandboxes().await;
        assert_eq!(ids(&list), ["boat"]);
        assert_eq!(fake.calls("boat_account").len(), 1);
        let refused = cloud.add_sandbox("e2b", "old", "k").await.unwrap_err();
        assert_eq!(refused.text, "Old needs an update");
        assert!(fake.calls("sandbox_add").is_empty());
    }

    #[tokio::test]
    async fn a_size_the_server_refuses_reads_the_saved_one_back() {
        let (fake, cloud) = fleet();
        cloud.want_sandboxes();
        settle().await;
        fake.hold("boat_set_size");
        cloud.set_boat_size("e2b", "huge");
        assert_eq!(cloud.boat_sizes("e2b").unwrap().picked, "huge");
        settle().await;
        fake.answer("boat_set_size", Err("not on this plan".into()));
        settle().await;
        assert_eq!(cloud.boat_sizes("e2b").unwrap().picked, "large");
    }

    #[tokio::test]
    async fn a_task_goes_to_its_pick_only_from_github_and_while_connected() {
        let (_, cloud) = fleet();
        let projects = [
            project("/p/app", "github.com/o/app"),
            project("/p/lab", "gitlab.com/o/lab"),
        ];
        for p in &projects {
            cloud.set_sandbox_pick(project_key(p), Some("e2b"));
        }
        assert!(!cloud.on_boat(&projects, Some("/p/app")), "no account is known yet");
        cloud.refresh_sandboxes().await;
        settle().await;
        assert_eq!(
            cloud.boat_target(&projects, Some("/p/app")),
            Some(BoatTarget {
                cwd: "/p/app".into(),
                remote: "github.com/o/app".into(),
                size: Some("large".into()),
                key: LOCAL.into(),
                provider: "e2b".into(),
            })
        );
        assert!(!cloud.on_boat(&projects, Some("/p/lab")));
        assert!(!cloud.on_boat(&projects, None));
    }

    fn row(id: &str, more: Value) -> crate::Server {
        let mut row = server(id, json!({ "cloud": true }));
        row.status = serde_json::from_value(more["status"].clone()).unwrap();
        row.boat = serde_json::from_value(more["boat"].clone()).unwrap();
        row
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_that_connects_by_itself_is_never_resumed() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        fake.on("resume_boat", |_, _| Ok(Value::Null));
        let here = tokio::spawn(cloud.machine_here(LOCAL, "m1"));
        settle().await;
        cloud.set_servers(vec![row("m1", json!({ "status": "connecting" }))]);
        settle().await;
        cloud.set_servers(vec![row("m1", json!({ "status": "connected" }))]);
        assert_eq!(here.await.unwrap(), Ok("m1".into()));
        assert!(fake.calls("resume_boat").is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_asleep_refused_or_silent_is_resumed() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        let tries = std::sync::atomic::AtomicUsize::new(0);
        fake.on("resume_boat", move |_, _| {
            match tries.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
                0 | 1 => Err("no such server m1".into()),
                _ => Ok(Value::Null),
            }
        });
        // Never listed: five seconds, then two tries before the app has read it.
        let from = tokio::time::Instant::now();
        assert_eq!(cloud.machine_here(LOCAL, "m1").await, Ok("m1".into()));
        assert_eq!(from.elapsed(), Duration::from_secs(6));
        for more in [
            json!({ "status": "disconnected" }),
            json!({ "status": "connected", "boat": { "phase": "stopped" } }),
        ] {
            let from = tokio::time::Instant::now();
            cloud.set_servers(vec![row("m1", more)]);
            assert_eq!(cloud.machine_here(LOCAL, "m1").await, Ok("m1".into()));
            assert_eq!(from.elapsed(), Duration::ZERO);
        }
        fake.on("resume_boat", |_, _| Err("its disk is gone".into()));
        assert_eq!(
            cloud.machine_here(LOCAL, "m1").await,
            Err(Error::new("its disk is gone"))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_another_server_made_is_waited_for_and_dropped_if_it_never_comes() {
        let (fake, cloud) = fleet();
        cloud.refresh_sandboxes().await;
        settle().await;
        fake.on("boat_start_machine", |server, args| {
            assert_eq!(server, "vps");
            assert_eq!(
                args,
                &json!({ "repo": "o/app", "size": "large", "provider": "cubicle" })
            );
            Ok(json!("b1"))
        });
        let io = cloud.sandbox_io("cubicle");
        assert_eq!(
            io.start("o/app").await,
            Err(Error::new("its machine never answered here"))
        );
        assert_eq!(fake.calls("boat_drop"), [("vps".into(), json!({ "id": "b1" }))]);

        let started = tokio::spawn(io.start("o/app"));
        settle().await;
        let mut servers = cloud.servers();
        servers.push(server("far-b1", json!({ "via": "vps", "viaMachine": "b1" })));
        cloud.set_servers(servers);
        assert_eq!(started.await.unwrap(), Ok("far-b1".into()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_of_this_macs_is_dropped_where_nothing_here_can_wake_it() {
        let (fake, cloud) = fleet();
        fake.on("boat_start_machine", |_, _| Ok(json!("b1")));
        fake.on("resume_boat", |_, _| Err("its disk is gone".into()));
        let io = cloud.sandbox_io("boat");
        assert!(io.start("o/app").await.is_err());
        assert_eq!(fake.calls("boat_drop"), []);

        fake.on("resume_boat", |_, _| Err("unknown command resume_boat".into()));
        assert!(io.start("o/app").await.is_err());
        assert_eq!(fake.calls("boat_drop"), [("local".into(), json!({ "id": "b1" }))]);
    }
}

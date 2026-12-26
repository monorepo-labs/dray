//! Dray Cloud as the reader's account sees it: each org's plan, credits and
//! Cloud projects, from the site's `/api/app/cloud` through the local server's
//! sign-in (`cloud_api`).

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use dray_core::projects::Project;
use futures::FutureExt;
use futures::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Answer, Cloud, CloudApp, DetectedSetup, LOCAL, ProjectSave, github_slug, server_of_path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    PastDue,
    Canceled,
    #[default]
    #[serde(other)]
    Active,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudPlan {
    pub name: String,
    pub price_cents: f64,
    /// Cloud spend the plan includes each period.
    pub included_cents: f64,
    /// Tasks whose machines may be awake at once, from the site's plan table.
    pub tasks_awake: Option<u32>,
    pub cents_per_hour: f64,
    pub period_start: String,
    pub period_end: String,
    pub status: PlanStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct UsageDay {
    pub day: String,
    pub seconds: f64,
    pub cents: f64,
}

/// Where a Cloud project's base stands. Boat's is [`crate::BaseStatus`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudBaseStatus {
    Building,
    Ready,
    OutOfDate,
    Failed,
    #[default]
    #[serde(other)]
    NotSetUp,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuildSummary {
    pub step: Option<String>,
    pub detail: Option<String>,
    pub started_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudProjectSummary {
    /// `owner/name` on GitHub.
    pub slug: String,
    pub branch: String,
    pub status: CloudBaseStatus,
    /// Apps switched on.
    pub apps: u32,
    pub built_at: Option<String>,
    /// The newest build, while one runs or after one failed.
    pub build: Option<BuildSummary>,
}

/// A machine size as the org sees it: `allowed` where its plan and Dray Cloud's
/// provider both take it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudMachineSize {
    pub id: String,
    pub name: String,
    pub vcpu: u32,
    pub memory_gb: u32,
    pub allowed: bool,
}

/// The site's own pages for the plan and for credits.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OrgLinks {
    pub manage: String,
    pub credits: String,
}

/// The Dray GitHub App on one of the org's GitHub owners.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Integration {
    pub login: String,
    pub installed: bool,
    pub repos: Vec<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudOrg {
    pub id: String,
    pub name: String,
    pub slug: String,
    /// GitHub owners linked to the org: a repo under one of them runs here.
    pub github: Vec<String>,
    pub plan: Option<CloudPlan>,
    pub credits_cents: f64,
    /// Absent from a site older than sizes.
    pub sizes: Option<Vec<CloudMachineSize>>,
    pub usage: Vec<UsageDay>,
    pub projects: Vec<CloudProjectSummary>,
    pub links: OrgLinks,
    pub integration: Vec<Integration>,
}

/// The reader's GitHub login, as a Cloud machine's commits name them. Agents
/// sign in on the machine itself, so the site holds no agent login.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CloudAccounts {
    pub github: Option<String>,
    pub manage: String,
}

/// Who changed the setup the next build would run, since the last one.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SetupChange {
    pub by: String,
    pub mine: bool,
    pub at: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Done,
    Running,
    Failed,
    #[default]
    #[serde(other)]
    Waiting,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BuildStep {
    pub name: String,
    pub detail: Option<String>,
    pub state: StepState,
    pub ms: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildStatus {
    #[default]
    Building,
    Ready,
    Failed,
    Canceled,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudBuild {
    pub id: String,
    pub status: BuildStatus,
    pub steps: Vec<BuildStep>,
    pub log: Vec<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
}

/// A project's base setup as saved. Env values never come with it: `reveal`
/// reads them one project at a time.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudProjectConfig {
    pub slug: String,
    /// `manage` or `names` (#1856). Absent from a site before the rule.
    pub access: Option<String>,
    pub branch: String,
    pub status: CloudBaseStatus,
    pub runtime: String,
    pub install: String,
    pub workspace: Option<String>,
    pub apps: Vec<CloudApp>,
    pub env: Vec<String>,
    /// The names in `env` saved as sensitive: never shown again, to anyone.
    pub sensitive: Vec<String>,
    pub changed: Option<SetupChange>,
    pub build: Option<CloudBuild>,
}

impl CloudProjectConfig {
    /// Whether the reader gets only what its variables are called, with no
    /// command, path or build output: they can neither push to the repo on
    /// GitHub nor run the org.
    pub fn names_only(&self) -> bool {
        self.access.as_deref() == Some("names")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Revealed {
    pub env: BTreeMap<String, String>,
    pub sensitive: Vec<String>,
}

/// Which org a repo's Cloud task runs under. The repo's owner names it: an org
/// linking that GitHub owner, or already holding the project. Only a repo two
/// orgs claim is asked about, and an answer given before stands.
#[derive(Clone, Debug, PartialEq)]
pub enum OrgPick {
    None,
    Org(Box<CloudOrg>),
    Ask(Vec<CloudOrg>),
}

impl OrgPick {
    /// The org, where there is one and no question.
    pub fn org(&self) -> Option<&CloudOrg> {
        match self {
            OrgPick::Org(org) => Some(org),
            _ => None,
        }
    }
}

/// Every org of the reader's that claims `slug`: one linking its GitHub owner,
/// or already holding the project.
pub fn claiming_orgs(orgs: &[CloudOrg], slug: &str) -> Vec<CloudOrg> {
    let owner = slug.split('/').next().unwrap_or(slug);
    let claims = |o: &&CloudOrg| {
        o.github.iter().any(|login| login.eq_ignore_ascii_case(owner))
            || o.projects.iter().any(|p| p.slug.eq_ignore_ascii_case(slug))
    };
    orgs.iter().filter(claims).cloned().collect()
}

/// `chosen` is the org the reader picked before, for a repo two of them claim.
pub fn org_for_repo(orgs: &[CloudOrg], slug: &str, chosen: Option<&str>) -> OrgPick {
    let mut matches = claiming_orgs(orgs, slug);
    match matches.len() {
        0 => OrgPick::None,
        1 => OrgPick::Org(matches.remove(0).into()),
        _ => match matches.iter().position(|o| Some(o.id.as_str()) == chosen) {
            Some(at) => OrgPick::Org(matches.remove(at).into()),
            None => OrgPick::Ask(matches),
        },
    }
}

/// The org is on a paid plan that is not canceled. Free is a plan row too, once
/// the org passed the card check or bought credits, and includes nothing.
pub fn paid_plan(org: &CloudOrg) -> bool {
    let plan = org.plan.as_ref();
    plan.is_some_and(|p| p.price_cents > 0.0 && p.status != PlanStatus::Canceled)
}

/// The org can run Cloud: a paid plan, or credit to spend, which a Free org has
/// from its trial or a top-up.
pub fn has_plan(org: &CloudOrg) -> bool {
    paid_plan(org) || org.credits_cents > 0.0
}

/// Cloud can run there: one org, and that org on a paid plan or holding credit.
/// A repo in two orgs waits on the reader's pick.
pub fn cloud_open(pick: &OrgPick) -> bool {
    pick.org().is_some_and(has_plan)
}

/// Hours left to run: the plan's this period, or on credit alone what the
/// balance buys. `None` with no rate to count by.
pub fn hours_left(org: &CloudOrg) -> Option<u64> {
    let plan = org.plan.as_ref().filter(|p| p.cents_per_hour != 0.0 && has_plan(org))?;
    if !paid_plan(org) {
        return Some((org.credits_cents / plan.cents_per_hour).floor() as u64);
    }
    let used = org.usage.iter().map(|d| d.seconds).sum::<f64>() / 3600.0;
    Some((plan.included_cents / plan.cents_per_hour - used).round().max(0.0) as u64)
}

/// "Starter · 138 h", or "Free · 50 h" on credit, as the org lists say it.
pub fn plan_line(org: &CloudOrg) -> String {
    if !has_plan(org) {
        return "No plan".into();
    }
    let name = org
        .plan
        .as_ref()
        .map_or_else(|| dollars(org.credits_cents), |p| p.name.clone());
    match hours_left(org) {
        Some(left) => format!("{name} · {} h", grouped(left)),
        None => name,
    }
}

/// "1,200".
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The org Settings › Cloud shows: `picked`, else the first on a plan, else the first.
pub fn page_org<'a>(orgs: &'a [CloudOrg], picked: Option<&str>) -> Option<&'a CloudOrg> {
    orgs.iter()
        .find(|o| Some(o.id.as_str()) == picked)
        .or_else(|| orgs.iter().find(|o| has_plan(o)))
        .or_else(|| orgs.first())
}

/// `m:ss` for a step's or a build's time, `h:mm:ss` past an hour.
pub fn clock(ms: f64) -> String {
    let total = (ms / 1000.0).floor().max(0.0) as u64;
    let (m, s) = (total / 60, total % 60);
    match m / 60 {
        0 => format!("{m}:{s:02}"),
        h => format!("{h}:{:02}:{s:02}", m % 60),
    }
}

/// "$19.50". Half a cent rounds up, as a browser's `toFixed` has it.
pub fn dollars(cents: f64) -> String {
    let dollars = cents / 100.0;
    // Only an odd eighth sits exactly between two cents.
    let tie = (dollars * 8.0) % 2.0 == 1.0;
    format!("${:.2}", if tie { dollars + 0.001 } else { dollars })
}

/// The plan's price as the Plan row says it: "$20 a month".
pub fn price(cents: f64) -> String {
    match cents % 100.0 == 0.0 {
        true => format!("${} a month", cents / 100.0),
        false => format!("{} a month", dollars(cents)),
    }
}

/// An RFC 3339 time as milliseconds.
pub(crate) fn millis(iso: &str) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(iso).ok()?;
    Some(at.timestamp_millis())
}

/// How long ago, at the one unit that matters: "now", "12 m ago", "2 h ago",
/// "3 d ago". `now` in milliseconds.
pub fn ago(iso: &str, now: i64) -> String {
    let minutes = (now - millis(iso).unwrap_or(now)).div_euclid(60_000);
    match minutes {
        ..1 => "now".into(),
        1..60 => format!("{minutes} m ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / 1440),
    }
}

/// One bar per day of the plan's period, in seconds run; `None` for a day still
/// to come. `now` in milliseconds.
pub fn usage_bars(plan: &CloudPlan, usage: &[UsageDay], now: i64) -> Vec<Option<f64>> {
    const DAY: i64 = 86_400_000;
    let (Some(start), Some(end)) = (millis(&plan.period_start), millis(&plan.period_end)) else {
        return Vec::new();
    };
    let days = (((end - start) as f64 / DAY as f64).round() as i64).max(1);
    let seconds_on = |at: i64| {
        let day = chrono::DateTime::from_timestamp_millis(at)?.format("%F").to_string();
        // The last row for a day is the one that counts.
        let row = usage.iter().rev().find(|u| u.day.get(..10) == Some(day.as_str()));
        row.map(|u| u.seconds)
    };
    let bar = |at: i64| (at <= now).then(|| seconds_on(at).unwrap_or(0.0));
    (0..days).map(|i| bar(start + i * DAY)).collect()
}

const PAGE_ORG: &str = "dray.cloudPageOrg";

fn chosen_key(slug: &str) -> String {
    format!("dray.cloudOrg.{}", slug.to_lowercase())
}

/// The account's Cloud state. `error` is `signed_out` while the app holds no
/// sign-in.
#[derive(Clone, Debug, Default)]
pub struct CloudAccountState {
    pub orgs: Option<Arc<Vec<CloudOrg>>>,
    pub accounts: Option<CloudAccounts>,
    pub error: Option<String>,
    pub loading: bool,
}

#[derive(Default)]
pub(crate) struct Account {
    wanted: bool,
    pub(crate) now: CloudAccountState,
    /// A project Settings › Cloud should open on, set by the composer's Set up.
    route: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Read {
    orgs: Vec<CloudOrg>,
    accounts: CloudAccounts,
}

fn project_path(org: &str, slug: &str) -> String {
    format!("orgs/{org}/projects/{slug}")
}

impl Cloud {
    /// One call to the site, as the reader's own sign-in. Signed out it fails with
    /// `signed_out` and asks nothing: a reader who skipped sign-in has no Cloud to
    /// ask about.
    pub(crate) fn site<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        method: &str,
        path: &str,
        body: Value,
    ) -> Answer<T> {
        let args = json!({ "method": method, "path": path, "body": body });
        // Asked each time, not remembered: a sign-in must count from the next call.
        let account = self.invoke::<Value>(LOCAL, "account_state", json!({}));
        let cloud = self.clone();
        async move {
            if account.await.is_ok_and(|a| a.is_object() && a["user"].is_null()) {
                return Err(crate::Error::new("signed_out"));
            }
            cloud.invoke(LOCAL, "cloud_api", args).await
        }
        .boxed()
    }

    pub fn cloud_project(&self, org: &str, slug: &str) -> Answer<CloudProjectConfig> {
        self.site("GET", &project_path(org, slug), Value::Null)
    }

    /// Every env value but a sensitive one's, which no one is shown.
    pub fn reveal_cloud_env(&self, org: &str, slug: &str) -> Answer<Revealed> {
        self.site("GET", &format!("{}/env", project_path(org, slug)), Value::Null)
    }

    pub fn save_cloud_project(&self, org: &str, slug: &str, setup: &ProjectSave) -> Answer<CloudProjectConfig> {
        self.site("PUT", &project_path(org, slug), json!(setup))
    }

    pub fn build_cloud_project(&self, org: &str, slug: &str) -> Answer<CloudProjectConfig> {
        self.site("POST", &format!("{}/build", project_path(org, slug)), Value::Null)
    }

    pub fn cancel_cloud_build(&self, org: &str, slug: &str) -> Answer<CloudProjectConfig> {
        self.site("DELETE", &format!("{}/build", project_path(org, slug)), Value::Null)
    }

    /// A project's setup read off its checkout where there is one, off GitHub
    /// otherwise, which This Mac's `gh` asks.
    pub fn detect_setup(&self, repo: &str, checkout: Option<&str>) -> Answer<DetectedSetup> {
        match checkout {
            Some(path) => self
                .invoke_newer(server_of_path(path), "detect_cloud_setup", json!({ "path": path }))
                .boxed(),
            None => self
                .invoke_newer(LOCAL, "detect_cloud_setup_github", json!({ "repo": repo }))
                .boxed(),
        }
    }

    pub fn account(&self) -> CloudAccountState {
        self.state().account.now.clone()
    }

    /// Reads the account, once, and again on every sign-in and sign-out from
    /// here on. A launch that never looks at Cloud never asks the site.
    pub fn want_account(&self) {
        if !std::mem::replace(&mut self.state().account.wanted, true) {
            self.run(self.refresh_cloud_account());
        }
    }

    pub(crate) fn account_changed(&self) {
        let wanted = self.state().account.wanted;
        if wanted {
            self.run(self.refresh_cloud_account());
        }
        let bots = self.state().bot_reads > 0;
        if bots {
            self.want_bots();
        }
    }

    pub fn refresh_cloud_account(&self) -> BoxFuture<'static, ()> {
        self.state().account.now.loading = true;
        self.changed();
        let read = self.site::<Read>("GET", "", Value::Null);
        let cloud = self.clone();
        async move {
            let read = read.await;
            {
                let now = &mut cloud.state().account.now;
                now.loading = false;
                now.error = None;
                match read {
                    Ok(read) => {
                        now.orgs = Some(Arc::new(read.orgs));
                        now.accounts = Some(read.accounts);
                    }
                    // What was read before stands.
                    Err(e) => now.error = Some(e.text),
                }
            }
            cloud.changed();
        }
        .boxed()
    }

    /// The org Settings › Cloud was last left on.
    pub fn picked_page_org(&self) -> Option<String> {
        self.saved(PAGE_ORG)
    }

    pub fn pick_page_org(&self, id: &str) {
        self.save(PAGE_ORG, id);
        self.changed();
    }

    /// The org the reader picked for a repo two of their orgs claim.
    pub fn chosen_org(&self, slug: &str) -> Option<String> {
        self.saved(&chosen_key(slug))
    }

    pub fn choose_org(&self, slug: &str, org: &str) {
        self.save(&chosen_key(slug), org);
        self.changed();
    }

    /// An org's Cloud projects: its saved ones, then every attached project whose
    /// repo it owns and has no base for yet, shown as not set up.
    pub fn project_rows(&self, org: &CloudOrg, orgs: &[CloudOrg], local: &[Project]) -> Vec<CloudProjectSummary> {
        let mut rows = org.projects.clone();
        let mut have: HashSet<String> = rows.iter().map(|p| p.slug.to_lowercase()).collect();
        for slug in local.iter().filter_map(|p| github_slug(p.remote.as_deref())) {
            if have.contains(&slug.to_lowercase()) {
                continue;
            }
            let here = match org_for_repo(orgs, slug, self.chosen_org(slug).as_deref()) {
                OrgPick::None => false,
                OrgPick::Org(picked) => picked.id == org.id,
                OrgPick::Ask(asked) => asked.iter().any(|o| o.id == org.id),
            };
            if here {
                have.insert(slug.to_lowercase());
                rows.push(CloudProjectSummary {
                    slug: slug.into(),
                    ..Default::default()
                });
            }
        }
        rows
    }

    /// The org a new task in `slug` would start on an unbuilt base in: Cloud is
    /// open to it and the project has no base. One out of date still starts it.
    pub fn needs_setup(&self, orgs: Option<&[CloudOrg]>, slug: Option<&str>) -> Option<CloudOrg> {
        let (orgs, slug) = (orgs?, slug?);
        let pick = org_for_repo(orgs, slug, self.chosen_org(slug).as_deref());
        let org = pick.org().filter(|_| cloud_open(&pick))?;
        let project = org.projects.iter().find(|p| p.slug.eq_ignore_ascii_case(slug));
        let built = [CloudBaseStatus::Ready, CloudBaseStatus::OutOfDate];
        (!project.is_some_and(|p| built.contains(&p.status))).then(|| org.clone())
    }

    /// Has Settings › Cloud open on `slug` under `org`, the one that runs it: the
    /// page's org follows, or a reader in several orgs would set the repo up
    /// under whichever the page last showed while the composer keeps asking for
    /// it under this one.
    pub fn open_cloud_project(&self, slug: &str, org: Option<&str>) {
        if let Some(org) = org {
            self.pick_page_org(org);
        }
        self.state().account.route = Some(slug.into());
    }

    /// The project to open on, once.
    pub fn take_cloud_route(&self) -> Option<String> {
        self.state().account.route.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, org, plan, project, settle};

    fn free() -> CloudPlan {
        CloudPlan {
            name: "Free".into(),
            price_cents: 0.0,
            included_cents: 0.0,
            ..plan()
        }
    }

    fn with(org: CloudOrg, change: impl FnOnce(&mut CloudOrg)) -> CloudOrg {
        let mut org = org;
        change(&mut org);
        org
    }

    fn holding(id: &str, github: &[&str], slug: &str, status: CloudBaseStatus) -> CloudOrg {
        let project = CloudProjectSummary {
            slug: slug.into(),
            branch: "main".into(),
            status,
            apps: 1,
            ..Default::default()
        };
        with(org(id, github), |o| o.projects = vec![project])
    }

    fn open(org: CloudOrg) -> bool {
        cloud_open(&org_for_repo(&[org], "x/app", None))
    }

    #[test]
    fn a_repo_runs_under_the_one_org_that_links_its_owner_in_any_case() {
        let a = org("a", &["Pennant-HQ"]);
        let pick = org_for_repo(&[a.clone(), org("b", &["other"])], "pennant-hq/pennant", None);
        assert_eq!(pick, OrgPick::Org(a.into()));
        assert!(cloud_open(&pick));
    }

    #[test]
    fn an_org_already_holding_the_project_owns_it() {
        let a = holding("a", &[], "x/app", CloudBaseStatus::Ready);
        assert_eq!(
            org_for_repo(std::slice::from_ref(&a), "x/app", None),
            OrgPick::Org(a.into())
        );
    }

    #[test]
    fn a_repo_no_org_claims_runs_nowhere() {
        let pick = org_for_repo(&[org("a", &["someone"])], "x/app", None);
        assert_eq!(pick, OrgPick::None);
        assert!(!cloud_open(&pick));
    }

    #[test]
    fn two_claiming_orgs_are_asked_about_once_and_the_answer_kept() {
        let cloud = Fake::new().cloud();
        let orgs = [org("a", &["x"]), org("b", &["x"])];
        let pick = org_for_repo(&orgs, "x/app", None);
        assert_eq!(pick, OrgPick::Ask(orgs.to_vec()));
        assert!(!cloud_open(&pick));
        cloud.choose_org("X/App", "b");
        let chosen = cloud.chosen_org("x/app");
        assert_eq!(chosen.as_deref(), Some("b"));
        assert_eq!(
            org_for_repo(&orgs, "x/app", chosen.as_deref()),
            OrgPick::Org(orgs[1].clone().into())
        );
        // A pick naming an org that no longer claims it asks again.
        assert!(matches!(org_for_repo(&orgs, "x/app", Some("gone")), OrgPick::Ask(_)));
    }

    #[test]
    fn cloud_is_off_only_with_no_paid_plan_and_no_credit() {
        let a =
            |plan: Option<CloudPlan>, credits| with(org("a", &["x"]), |o| (o.plan, o.credits_cents) = (plan, credits));
        let status = |status| Some(CloudPlan { status, ..plan() });
        assert!(!open(a(None, 0.0)));
        assert!(!open(a(status(PlanStatus::Canceled), 0.0)));
        assert!(open(a(status(PlanStatus::PastDue), 0.0)));
        assert!(!open(a(Some(free()), 0.0)));
        assert!(open(a(Some(free()), 500.0)));
        assert!(open(a(None, 500.0)));
    }

    #[test]
    fn setup_is_wanted_where_cloud_is_open_and_no_base_is_ready() {
        let cloud = Fake::new().cloud();
        let needs = |org: &CloudOrg| cloud.needs_setup(Some(std::slice::from_ref(org)), Some("x/app"));
        let a = org("a", &["x"]);
        assert_eq!(needs(&a), Some(a.clone()));
        assert_eq!(needs(&holding("a", &["x"], "x/app", CloudBaseStatus::Ready)), None);
        // An out-of-date base is still a base to start on.
        assert_eq!(needs(&holding("a", &["x"], "x/app", CloudBaseStatus::OutOfDate)), None);
        assert!(needs(&holding("a", &["x"], "x/app", CloudBaseStatus::Failed)).is_some());
        assert_eq!(needs(&with(a, |o| o.plan = None)), None);
        assert_eq!(cloud.needs_setup(None, Some("x/app")), None);
    }

    #[test]
    fn attached_repos_the_org_owns_follow_its_saved_ones_once() {
        let a = holding("a", &["x"], "x/one", CloudBaseStatus::Ready);
        let local = [
            "github.com/x/one",
            "github.com/x/two",
            "github.com/x/two",
            "github.com/y/three",
            "gitlab.com/x/four",
        ];
        let local = local.map(|remote| project(&format!("/p/{remote}"), remote));
        let rows = Fake::new().cloud().project_rows(&a, std::slice::from_ref(&a), &local);
        let rows: Vec<_> = rows.iter().map(|r| (r.slug.as_str(), r.status)).collect();
        assert_eq!(
            rows,
            [("x/one", CloudBaseStatus::Ready), ("x/two", CloudBaseStatus::NotSetUp)]
        );
    }

    #[test]
    fn clocks_prices_and_ages_read_as_the_page_says_them() {
        assert_eq!(clock(76_000.0), "1:16");
        assert_eq!(clock(3_725_000.0), "1:02:05");
        assert_eq!(price(2000.0), "$20 a month");
        assert_eq!(price(1950.0), "$19.50 a month");
        let sums = [12.5, 37.5, 10.5, 1950.0].map(dollars);
        assert_eq!(sums, ["$0.13", "$0.38", "$0.10", "$19.50"]);
        let now = millis("2026-01-10T12:00:00Z").unwrap();
        let ages = [
            "2026-01-10T11:59:30Z",
            "2026-01-10T11:48:00Z",
            "2026-01-10T10:00:00Z",
            "2026-01-07T12:00:00Z",
        ];
        assert_eq!(ages.map(|at| ago(at, now)), ["now", "12 m ago", "2 h ago", "3 d ago"]);
        assert_eq!(ago("2026-01-10T12:05:00Z", now), "now", "a clock running ahead");
    }

    #[test]
    fn a_bar_is_given_per_day_of_the_period_and_none_for_days_ahead() {
        let usage = [UsageDay {
            day: "2026-11-19".into(),
            seconds: 3600.0,
            cents: 10.0,
        }];
        let bars = usage_bars(&plan(), &usage, millis("2026-11-20T12:00:00Z").unwrap());
        assert_eq!(bars.len(), 30);
        assert_eq!(bars[..4], [Some(0.0), Some(3600.0), Some(0.0), None]);
    }

    #[test]
    fn every_claiming_org_is_listed_with_its_plan_and_hours_left() {
        let a = with(org("a", &["x"]), |o| {
            o.usage = vec![UsageDay {
                day: "2026-11-19".into(),
                seconds: 62.0 * 3600.0,
                cents: 620.0,
            }];
        });
        let b = with(org("b", &["X"]), |o| o.plan = None);
        let all = [a.clone(), b.clone(), org("c", &["y"])];
        assert_eq!(claiming_orgs(&all, "x/app"), [a.clone(), b.clone()]);
        assert_eq!((hours_left(&a), plan_line(&a)), (Some(138), "Starter · 138 h".into()));
        assert_eq!((hours_left(&b), plan_line(&b)), (None, "No plan".into()));
        let big = with(org("big", &[]), |o| {
            o.plan = Some(CloudPlan {
                name: "Pro".into(),
                included_cents: 12000.0,
                ..plan()
            });
        });
        assert_eq!(plan_line(&big), "Pro · 1,200 h");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn a_free_org_opens_cloud_only_while_it_holds_credit() {
        let f = |credits| {
            with(org("f", &["x"]), |o| {
                (o.plan, o.credits_cents) = (Some(free()), credits)
            })
        };
        assert!(!open(f(0.0)));
        assert_eq!(plan_line(&f(0.0)), "No plan");
        assert!(open(f(500.0)));
        assert_eq!(hours_left(&f(500.0)), Some(50));
        assert_eq!(plan_line(&f(500.0)), "Free · 50 h");
    }

    #[test]
    fn the_page_shows_the_org_last_picked_else_the_first_on_a_plan() {
        let cloud = Fake::new().cloud();
        let bare = with(org("bare", &[]), |o| o.plan = None);
        let all = [bare, org("paid", &[])];
        let shown = |picked: Option<&str>| page_org(&all, picked).map(|o| o.id.as_str());
        assert_eq!(shown(cloud.picked_page_org().as_deref()), Some("paid"));
        cloud.pick_page_org("bare");
        assert_eq!(shown(cloud.picked_page_org().as_deref()), Some("bare"));
        assert_eq!(shown(Some("gone")), Some("paid"));
        assert_eq!(page_org(&[], None), None);
    }

    #[test]
    fn set_up_opens_the_project_under_the_org_that_runs_it() {
        let cloud = Fake::new().cloud();
        let orgs = [org("a", &["acme"]), org("b", &["octo"])];
        cloud.pick_page_org("a");
        let runs = cloud.needs_setup(Some(&orgs), Some("octo/app")).unwrap();
        assert_eq!(runs.id, "b");
        cloud.open_cloud_project("octo/app", Some(&runs.id));
        assert_eq!(cloud.picked_page_org().as_deref(), Some("b"));
        assert_eq!(cloud.take_cloud_route().as_deref(), Some("octo/app"));
        assert_eq!(cloud.take_cloud_route(), None);
    }

    #[tokio::test]
    async fn a_failed_read_keeps_what_was_read_and_a_sign_in_reads_again() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        cloud.event(LOCAL, "account_changed", &Value::Null);
        assert!(fake.calls("cloud_api").is_empty(), "nobody looked at Cloud");
        fake.on("cloud_api", |_, _| {
            Ok(json!({
                "orgs": [{ "id": "a", "github": ["x"], "creditsCents": 500, "plan": null }],
                "accounts": { "github": "ada", "manage": "" },
            }))
        });
        cloud.want_account();
        cloud.want_account();
        assert!(cloud.account().loading);
        settle().await;
        assert_eq!(
            fake.calls("cloud_api"),
            [(LOCAL.into(), json!({ "method": "GET", "path": "", "body": null }))]
        );
        assert!(cloud.cloud_allowed("x/app") && !cloud.cloud_allowed("y/app"));
        fake.on("cloud_api", |_, _| Err("signed_out".into()));
        cloud.event(LOCAL, "account_changed", &Value::Null);
        settle().await;
        let now = cloud.account();
        assert_eq!((now.error.as_deref(), now.loading), (Some("signed_out"), false));
        assert_eq!(now.orgs.unwrap()[0].id, "a");
    }

    #[tokio::test]
    async fn a_project_is_read_saved_and_built_at_its_own_address() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        fake.on("cloud_api", |_, _| Ok(json!({ "slug": "x/app", "access": "names" })));
        fake.on("detect_cloud_setup", |_, _| Ok(json!({ "runtime": "Node" })));
        assert!(cloud.cloud_project("a", "x/app").await.unwrap().names_only());
        let _ = cloud.save_cloud_project("a", "x/app", &ProjectSave::default()).await;
        let _ = cloud.build_cloud_project("a", "x/app").await;
        let _ = cloud.cancel_cloud_build("a", "x/app").await;
        let _ = cloud.reveal_cloud_env("a", "x/app").await;
        let asked: Vec<_> = fake.calls("cloud_api").into_iter().map(|(_, args)| args).collect();
        let at: Vec<_> = asked
            .iter()
            .map(|a| (a["method"].as_str().unwrap(), a["path"].as_str().unwrap()))
            .collect();
        assert_eq!(
            at,
            [
                ("GET", "orgs/a/projects/x/app"),
                ("PUT", "orgs/a/projects/x/app"),
                ("POST", "orgs/a/projects/x/app/build"),
                ("DELETE", "orgs/a/projects/x/app/build"),
                ("GET", "orgs/a/projects/x/app/env"),
            ]
        );
        assert_eq!(asked[1]["body"]["apps"], json!([]));
        let found = cloud.detect_setup("x/app", Some("dray://vps/src/app")).await.unwrap();
        assert_eq!(found.runtime.as_deref(), Some("Node"));
        assert_eq!(fake.calls("detect_cloud_setup")[0].0, "vps");
        assert!(cloud.detect_setup("x/app", None).await.is_err());
        assert_eq!(fake.calls("detect_cloud_setup_github")[0].1, json!({ "repo": "x/app" }));
    }
}

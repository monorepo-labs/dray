//! Dray Cloud (#857): hosted machines, each a server marked `cloud`, one per
//! task. A new task on Cloud starts its own and clones its repo there.

use std::sync::Arc;

use dray_core::harness::Harness;
use dray_core::harness::acp_agent::{AcpAgent, same_agent};
use dray_core::projects::Project;
use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Cloud, Error, LOCAL, org_for_repo, server_of_path};

/// Whether the reader is signed in to a Dray account, whose machines these are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudInfo {
    pub on: bool,
    /// The account's machines have been listed since it signed in, so one
    /// without a row does not exist.
    pub listed: bool,
    /// Why the last listing failed.
    pub error: Option<String>,
}

/// New bot's Cloud pick: no server yet, since the bot's machine is made on Create.
pub const CLOUD_BOT: &str = "cloud:";

/// Cloud for tasks is on hold (#1862): the composer offers no Cloud and no task
/// starts there. Cloud runs bots alone.
pub const CLOUD_TASKS: bool = false;

/// A machine size's id is its spec, as the site mints them.
pub const DEFAULT_SIZE: &str = "4cpu-8gb";

const PICKS: &str = "dray.cloudPicks";
/// The size the last new task was given on Cloud, which the next one starts on.
const SIZE: &str = "dray.cloudSize";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceStep {
    Starting,
    Cloning,
}

/// The last cloud step that failed, and for which task: `None` for a new one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFailure {
    pub session_id: Option<String>,
    pub message: String,
}

#[derive(Default)]
pub(crate) struct Placing {
    info: CloudInfo,
    info_wanted: bool,
    /// An event said how things stand, so the first read's older answer is not wanted.
    info_heard: bool,
    step: Option<PlaceStep>,
    failure: Option<CloudFailure>,
}

fn is_size_id(id: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    id.strip_suffix("gb")
        .and_then(|id| id.split_once("cpu-"))
        .is_some_and(|(cpu, gb)| digits(cpu) && digits(gb))
}

/// The `owner/repo` a project's remote names on GitHub, which is what a cloud
/// machine clones. Any other remote has nothing to clone from there.
pub fn github_slug(remote: Option<&str>) -> Option<&str> {
    let remote = remote?;
    let host = remote
        .strip_prefix("www.")
        .or_else(|| remote.strip_prefix("ssh."))
        .unwrap_or(remote);
    let slug = host.strip_prefix("github.com/")?;
    let (owner, name) = slug.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some(slug)
}

/// Every checkout of one repository is one project, whichever machine holds it.
pub(crate) fn project_key(project: &Project) -> &str {
    project.remote.as_deref().unwrap_or(&project.path)
}

/// A machine of a task's own, with the repo on it.
#[derive(Clone, Debug)]
pub struct Placed {
    pub server: String,
    pub path: String,
    /// The machine's project list after the clone, to merge into the sidebar's.
    pub cloned: Vec<Project>,
}

/// A placement under way, which several may wait on.
pub type Placement = Shared<BoxFuture<'static, Result<Placed, Error>>>;

/// Told each step a placement comes to, on some other thread. It must not start,
/// take or drop a warm machine: one's steps are told under its lock, in order.
pub type OnStep = Arc<dyn Fn(PlaceStep) + Send + Sync>;

/// What placement reaches, apart so a test can stand in for the machine.
pub trait PlaceIo: Send + Sync {
    /// Starts a machine that gets GitHub tokens for `slug`, `owner/name`.
    /// Answers its server id.
    fn start(&self, slug: &str) -> BoxFuture<'static, Result<String, Error>>;
    fn clone_repo(&self, server: &str, slug: &str) -> BoxFuture<'static, Result<Vec<Project>, Error>>;
    /// Deletes it. Nobody waits on that.
    fn drop_machine(&self, server: &str);
}

/// What a machine is called where one fails: Dray's own.
pub const CLOUD_NOUN: &str = "cloud machine";

/// Starts a machine of its own for a new task in the project whose remote is
/// `remote`, and clones the repo there. A machine whose clone failed is deleted,
/// so a retry starts clean and nothing is left running for nothing. `noun` names
/// the machine in a failure. `warm` is a placement already started for this
/// task, taken where it lands and placed afresh where it failed.
pub async fn place_task(
    remote: Option<&str>,
    io: &dyn PlaceIo,
    on_step: OnStep,
    noun: &str,
    warm: Option<Placement>,
) -> Result<Placed, Error> {
    let Some(slug) = github_slug(remote) else {
        return Err(Error::new(format!("A {noun} runs projects with a GitHub remote.")));
    };
    if let Some(warm) = warm {
        match warm.await {
            Ok(placed) => return Ok(placed),
            Err(e) => log::warn!("a warm {noun} failed, starting another: {e}"),
        }
    }
    on_step(PlaceStep::Starting);
    let server = io
        .start(slug)
        .await
        .map_err(|e| Error::new(format!("Couldn't start the {noun}: {e}")))?;
    on_step(PlaceStep::Cloning);
    let found = io.clone_repo(&server, slug).await.and_then(|cloned| {
        let tail = format!("/{}", slug.split('/').next_back().unwrap_or(slug));
        let project = cloned
            .iter()
            .find(|p| p.remote.as_deref() == remote)
            .or_else(|| cloned.iter().find(|p| p.path.ends_with(&tail)));
        match project.map(|p| p.path.clone()) {
            Some(path) => Ok((path, cloned)),
            None => Err(Error::new("the machine didn't list it afterwards")),
        }
    });
    match found {
        Ok((path, cloned)) => Ok(Placed { server, path, cloned }),
        Err(e) => {
            io.drop_machine(&server);
            Err(Error::new(format!("Couldn't clone {slug} onto its {noun}: {e}")))
        }
    }
}

impl Cloud {
    /// Adds the agent `harness` names onto `to` where `from` added it and `to`
    /// lacks it, so a task on a fresh machine runs the agent the reader picked.
    /// Nothing for one of Dray's own, or one `from` doesn't hold.
    pub async fn carry_agent(&self, harness: Harness, from: &str, to: &str) -> Result<(), Error> {
        let Harness::Acp(id) = harness else { return Ok(()) };
        if from == to {
            return Ok(());
        }
        let held = async |server: &str| {
            let all = self.invoke::<Vec<AcpAgent>>(server, "acp_agents", json!({})).await?;
            Ok::<_, Error>(all.into_iter().find(|a| a.id == id))
        };
        let Some(agent) = held(from).await? else {
            return Ok(());
        };
        match held(to).await? {
            None => {
                let args = json!({ "agent": agent });
                self.invoke::<Value>(to, "acp_agent_adopt", args).await.map(drop)
            }
            // Ids are picked per machine, so the same one may name another agent there.
            Some(there) if !same_agent(&there, &agent) => Err(Error::new(format!(
                "{id} names another agent on that machine; remove it there, or add this one under another name"
            ))),
            Some(_) => Ok(()),
        }
    }
}

/// Clones on the machine and deletes it, which every kind of machine does alike.
pub(crate) fn clone_on(cloud: &Cloud, server: &str, slug: &str) -> BoxFuture<'static, Result<Vec<Project>, Error>> {
    cloud
        .invoke(server, "clone_github_repo", json!({ "slug": slug }))
        .boxed()
}

pub(crate) fn drop_machine(cloud: &Cloud, server: &str) {
    cloud.tell(LOCAL, "drop_cloud_machine", json!({ "id": server }));
}

struct DrayCloud(Cloud);

impl PlaceIo for DrayCloud {
    fn start(&self, slug: &str) -> BoxFuture<'static, Result<String, Error>> {
        let args = json!({
            "repo": slug,
            "org": self.0.org_paying_for(slug),
            "size": self.0.cloud_size_for(slug, None),
        });
        self.0.invoke(LOCAL, "start_cloud_machine", args).boxed()
    }

    fn clone_repo(&self, server: &str, slug: &str) -> BoxFuture<'static, Result<Vec<Project>, Error>> {
        clone_on(&self.0, server, slug)
    }

    fn drop_machine(&self, server: &str) {
        drop_machine(&self.0, server);
    }
}

impl Cloud {
    /// Reads whether the reader is signed in, and follows it from here on.
    pub fn want_info(&self) {
        if std::mem::replace(&mut self.state().placing.info_wanted, true) {
            return;
        }
        let read = self.invoke::<CloudInfo>(LOCAL, "cloud_info", json!({}));
        let cloud = self.clone();
        self.run(async move {
            let Ok(now) = read.await else { return };
            {
                let placing = &mut cloud.state().placing;
                if placing.info_heard {
                    return;
                }
                placing.info = now;
            }
            cloud.changed();
        });
    }

    pub(crate) fn info_changed(&self, payload: &Value) {
        {
            let placing = &mut self.state().placing;
            if !placing.info_wanted {
                return;
            }
            placing.info_heard = true;
            placing.info = serde_json::from_value(payload.clone()).unwrap_or_default();
        }
        self.changed();
    }

    pub fn info(&self) -> CloudInfo {
        self.state().placing.info.clone()
    }

    /// Signed in: the only state in which Cloud is offered as a place to run.
    pub fn cloud_ready(&self) -> bool {
        self.state().placing.info.on
    }

    /// Which projects send new tasks to Cloud, by project key.
    pub fn cloud_picks(&self) -> Vec<String> {
        self.saved(PICKS).unwrap_or_default()
    }

    pub fn cloud_picked(&self, key: &str) -> bool {
        self.cloud_picks().iter().any(|k| k == key)
    }

    /// Picks Cloud for a project's new tasks, or takes the pick off.
    pub fn set_cloud_pick(&self, key: &str, on: bool) {
        if self.cloud_picked(key) == on {
            return;
        }
        self.edit(PICKS, |picks: &mut Vec<String>| {
            picks.retain(|k| k != key);
            if on {
                picks.push(key.into());
            }
        });
        self.changed();
    }

    /// The last size picked. One from before sizes were named by spec reads as
    /// the default.
    pub fn cloud_size(&self) -> String {
        let saved = self.saved(SIZE).filter(|s: &String| is_size_id(s));
        saved.unwrap_or_else(|| DEFAULT_SIZE.into())
    }

    pub fn set_cloud_size(&self, size: &str) {
        if self.cloud_size() == size {
            return;
        }
        self.save(SIZE, size);
        self.changed();
    }

    /// The size a task in `slug` starts on: `picked`, or the last one, where its
    /// org may start it, else the default.
    pub fn cloud_size_for(&self, slug: &str, picked: Option<&str>) -> String {
        let picked = picked.map_or_else(|| self.cloud_size(), str::to_string);
        match self.sizes_allowed(slug) {
            Some(allowed) if !allowed.contains(&picked) => DEFAULT_SIZE.into(),
            _ => picked,
        }
    }

    /// Whether the reader's account may run `slug` on Cloud: one org claims it,
    /// and that org is on a plan. No before the account is read.
    pub fn cloud_allowed(&self, slug: &str) -> bool {
        self.pick_for(slug).is_some_and(|pick| crate::cloud_open(&pick))
    }

    /// The org that pays for `slug`'s machines, where the account names one.
    fn org_paying_for(&self, slug: &str) -> Option<String> {
        Some(self.pick_for(slug)?.org()?.id.clone())
    }

    /// The size ids that org may start. `None` before the account is read, and
    /// from a site older than sizes.
    fn sizes_allowed(&self, slug: &str) -> Option<Vec<String>> {
        let pick = self.pick_for(slug)?;
        let sizes = pick.org()?.sizes.as_ref()?;
        Some(sizes.iter().filter(|z| z.allowed).map(|z| z.id.clone()).collect())
    }

    fn pick_for(&self, slug: &str) -> Option<crate::OrgPick> {
        let orgs = self.account().orgs?;
        Some(org_for_repo(&orgs, slug, self.chosen_org(slug).as_deref()))
    }

    /// Whether a new task in `path` goes to a fresh cloud machine: Cloud picked
    /// for its project and open to the repo's org, or `path` itself a checkout
    /// on one, which reusing would hand one task's machine to another.
    pub fn on_cloud(&self, projects: &[Project], path: Option<&str>) -> bool {
        CLOUD_TASKS && self.would_be_on_cloud(projects, path)
    }

    fn would_be_on_cloud(&self, projects: &[Project], path: Option<&str>) -> bool {
        let project = path.and_then(|path| projects.iter().find(|p| p.path == path));
        let Some((project, slug)) = project.and_then(|p| Some((p, github_slug(p.remote.as_deref())?))) else {
            return false;
        };
        (self.cloud_picked(project_key(project)) && self.cloud_allowed(slug))
            || (self.cloud_ready() && self.is_cloud(server_of_path(&project.path)))
    }

    /// Placement's calls for a task machine on Dray Cloud.
    pub fn cloud_io(&self) -> Arc<dyn PlaceIo> {
        Arc::new(DrayCloud(self.clone()))
    }

    /// Where a placement is, for the composer's notice. `None` while none runs.
    pub fn placing(&self) -> Option<PlaceStep> {
        self.state().placing.step
    }

    pub fn set_placing(&self, step: Option<PlaceStep>) {
        self.state().placing.step = step;
        self.changed();
    }

    pub fn cloud_failure(&self) -> Option<CloudFailure> {
        self.state().placing.failure.clone()
    }

    pub fn set_cloud_failure(&self, failure: Option<CloudFailure>) {
        if self.cloud_failure() == failure {
            return;
        }
        self.state().placing.failure = failure;
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::testing::{Fake, Machines, account, org, project};

    const REMOTE: &str = "github.com/octocat/app";

    fn quiet() -> OnStep {
        Arc::new(|_| {})
    }

    async fn place(io: &Machines) -> Result<Placed, Error> {
        place_task(Some(REMOTE), io, quiet(), CLOUD_NOUN, None).await
    }

    #[tokio::test]
    async fn every_task_gets_a_machine_of_its_own_and_its_clone() {
        let io = Machines::new(REMOTE);
        let steps = Arc::new(Mutex::new(Vec::new()));
        let heard = steps.clone();
        let on_step: OnStep = Arc::new(move |s| heard.lock().unwrap().push(s));
        let first = place_task(Some(REMOTE), &io, on_step, CLOUD_NOUN, None).await.unwrap();
        let second = place(&io).await.unwrap();
        assert_eq!(
            (first.server.as_str(), first.path.as_str()),
            ("m1", "dray://m1/root/dray/app")
        );
        assert_eq!(second.server, "m2");
        let did = io.did();
        assert_eq!(did.clones, ["m1:octocat/app", "m2:octocat/app"]);
        // Each machine is bound to the repo it clones, for its GitHub tokens.
        assert_eq!(did.repos, ["octocat/app", "octocat/app"]);
        assert_eq!(*steps.lock().unwrap(), [PlaceStep::Starting, PlaceStep::Cloning]);
    }

    fn goose() -> Harness {
        serde_json::from_value(json!("acp:goose")).unwrap()
    }

    fn added(command: &str) -> Value {
        json!([{ "id": "goose", "label": "Goose", "command": command, "args": ["acp"] }])
    }

    #[tokio::test]
    async fn an_added_agent_goes_along_to_a_machine_that_lacks_it() {
        let fake = Fake::new();
        fake.on("acp_agents", |server, _| {
            Ok(if server == LOCAL { added("goose") } else { json!([]) })
        });
        fake.on("acp_agent_adopt", |_, args| Ok(args["agent"].clone()));
        let cloud = fake.cloud();
        cloud.carry_agent(goose(), LOCAL, "m1").await.unwrap();
        let took = fake.calls("acp_agent_adopt");
        assert_eq!(
            (took[0].0.as_str(), &took[0].1["agent"]["command"]),
            ("m1", &json!("goose"))
        );

        cloud.carry_agent(goose(), "m2", "m1").await.unwrap();
        cloud.carry_agent(goose(), LOCAL, LOCAL).await.unwrap();
        cloud.carry_agent(Harness::Pi, LOCAL, "m1").await.unwrap();
        assert_eq!(
            fake.calls("acp_agent_adopt").len(),
            1,
            "none to take, or nowhere to take it"
        );
    }

    #[tokio::test]
    async fn an_id_that_names_another_agent_there_is_refused() {
        let fake = Fake::new();
        fake.on("acp_agents", |server, _| {
            Ok(added(match server {
                LOCAL => "goose",
                "same" => "/usr/local/bin/goose",
                _ => "gander",
            }))
        });
        let cloud = fake.cloud();
        cloud.carry_agent(goose(), LOCAL, "same").await.unwrap();
        let why = cloud.carry_agent(goose(), LOCAL, "m1").await.unwrap_err();
        assert!(why.text.starts_with("goose names another agent on that machine"));
        assert!(fake.calls("acp_agent_adopt").is_empty());
    }

    #[tokio::test]
    async fn no_machine_starting_is_said_plainly() {
        let io = Machines::new(REMOTE);
        io.fail_start("Couldn't reach Dray Cloud: connection refused");
        assert_eq!(
            place(&io).await.unwrap_err().text,
            "Couldn't start the cloud machine: Couldn't reach Dray Cloud: connection refused"
        );
        assert!(io.did().clones.is_empty());
    }

    #[tokio::test]
    async fn a_machine_whose_clone_failed_is_deleted_and_says_why() {
        let io = Machines::new(REMOTE);
        io.fail_clone("repository not found");
        assert_eq!(
            place(&io).await.unwrap_err().text,
            "Couldn't clone octocat/app onto its cloud machine: repository not found"
        );
        assert_eq!(io.did().dropped, ["m1"]);
    }

    #[tokio::test]
    async fn a_clone_the_machine_does_not_list_is_a_failed_one() {
        let io = Machines::new("github.com/octocat/other");
        assert_eq!(
            place_task(Some("github.com/octocat/app2"), &io, quiet(), CLOUD_NOUN, None)
                .await
                .unwrap_err()
                .text,
            "Couldn't clone octocat/app2 onto its cloud machine: the machine didn't list it afterwards"
        );
        // Listed under another remote's spelling, it is found by its folder.
        assert_eq!(place(&io).await.unwrap().path, "dray://m2/root/dray/app");
    }

    #[tokio::test]
    async fn a_machine_already_started_is_taken_and_a_failed_one_replaced() {
        let io = Machines::new(REMOTE);
        let warm = Placed {
            server: "w1".into(),
            path: "dray://w1/root/dray/app".into(),
            cloned: vec![],
        };
        let ready = async { Ok(warm) }.boxed().shared();
        let placed = place_task(Some(REMOTE), &io, quiet(), "Boat machine", Some(ready)).await;
        assert_eq!(placed.unwrap().server, "w1");
        assert_eq!(io.did().started, 0);

        let gone = async { Err(Error::new("gone")) }.boxed().shared();
        let placed = place_task(Some(REMOTE), &io, quiet(), "Boat machine", Some(gone)).await;
        assert_eq!(placed.unwrap().server, "m1");
    }

    #[tokio::test]
    async fn a_project_with_no_github_remote_is_refused_before_anything_starts() {
        let io = Machines::new(REMOTE);
        let refused = place_task(Some("gitlab.com/a/b"), &io, quiet(), CLOUD_NOUN, None).await;
        assert_eq!(
            refused.unwrap_err().text,
            "A cloud machine runs projects with a GitHub remote."
        );
        assert_eq!(io.did().started, 0);
    }

    #[test]
    fn only_a_github_remote_has_a_slug() {
        assert_eq!(github_slug(Some("github.com/octocat/app")), Some("octocat/app"));
        assert_eq!(github_slug(Some("gitlab.com/octocat/app")), None);
        assert_eq!(github_slug(None), None);
        // GitHub's other hosts, as an older server keys them.
        assert_eq!(github_slug(Some("ssh.github.com/octocat/app")), Some("octocat/app"));
        assert_eq!(github_slug(Some("www.github.com/octocat/app")), Some("octocat/app"));
        assert_eq!(github_slug(Some("notgithub.com/octocat/app")), None);
        assert_eq!(github_slug(Some("github.com/octocat/app/tree")), None);
        assert_eq!(github_slug(Some("github.com/octocat/")), None);
    }

    #[test]
    fn a_picked_projects_task_goes_to_cloud_only_while_its_org_allows_it() {
        let cloud = Fake::new().cloud();
        let projects = [project("/p/app", REMOTE)];
        let on = |projects: &[Project], path| {
            let would = cloud.would_be_on_cloud(projects, Some(path));
            // Cloud for tasks on hold (#1862): no task goes there, whatever was picked.
            assert_eq!(cloud.on_cloud(projects, Some(path)), CLOUD_TASKS && would);
            would
        };
        assert!(!on(&projects, "/p/app"));
        cloud.set_cloud_pick(REMOTE, true);
        assert!(!on(&projects, "/p/app"), "no org has claimed it");
        account(&cloud, vec![org("a", &["octocat"])]);
        assert!(on(&projects, "/p/app"));
        assert!(!on(&[project("/p/x", "gitlab.com/octocat/app")], "/p/x"));
        cloud.set_cloud_pick(REMOTE, false);
        assert!(!on(&projects, "/p/app"));
    }

    #[test]
    fn a_size_its_org_may_not_start_falls_back_to_the_default() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        cloud.set_cloud_size("8cpu-16gb");
        assert_eq!(fake.saved("dray.cloudSize"), Some(json!("8cpu-16gb")));
        assert_eq!(
            cloud.cloud_size_for("x/app", None),
            "8cpu-16gb",
            "the account is unread"
        );
        let size = |id: &str, allowed| crate::CloudMachineSize {
            id: id.into(),
            allowed,
            ..Default::default()
        };
        let mut a = org("a", &["x"]);
        a.sizes = Some(vec![size("4cpu-8gb", true), size("8cpu-16gb", false)]);
        account(&cloud, vec![a]);
        assert_eq!(cloud.cloud_size_for("x/app", None), DEFAULT_SIZE);
        assert_eq!(cloud.cloud_size_for("y/app", None), "8cpu-16gb", "no org to ask");
    }

    #[test]
    fn a_size_from_before_they_were_named_by_spec_reads_as_the_default() {
        for (saved, reads) in [
            ("large", DEFAULT_SIZE),
            ("8cpu-16gb", "8cpu-16gb"),
            ("cpu-gb", DEFAULT_SIZE),
        ] {
            let fake = Fake::new();
            fake.keep(SIZE, json!(saved));
            assert_eq!(fake.cloud().cloud_size(), reads);
        }
    }

    #[test]
    fn the_first_read_never_undoes_what_an_event_said() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        cloud.event(LOCAL, "cloud_changed", &json!({ "on": true, "error": null }));
        assert!(!cloud.cloud_ready(), "nobody wanted it");
        fake.hold("cloud_info");
        cloud.want_info();
        cloud.want_info();
        cloud.event("vps", "cloud_changed", &json!({ "on": false, "error": null }));
        cloud.event(LOCAL, "cloud_changed", &json!({ "on": true, "error": null }));
        assert_eq!(fake.calls("cloud_info").len(), 1);
        fake.answer("cloud_info", Ok(json!({ "on": false, "error": null })));
        assert!(cloud.cloud_ready());
    }
}

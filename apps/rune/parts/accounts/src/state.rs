//! What the tab knows and the reads behind it: `useAgentAccounts`,
//! `useAgentAvailability`, `useGithub` and `useCloudWake`. Nothing here draws.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx};
use ui_base::{App, json};

use crate::data::{
    Account, AccountState, AgentAccounts, AuthOption, Availability, Integrations, RegistryAgent, auth_id, read,
    read_list,
};
use crate::machines::{self, Held, LOCAL, Machine, call_on};
use crate::{launch, marks};

/// Looking again for a missing agent costs the server a login shell each, so
/// focus flicking between windows asks at most this often.
const RECHECK_GAP: Duration = Duration::from_secs(15);

/// How long a copy button says so (`useCopied`).
const COPIED: Duration = Duration::from_millis(1600);

/// The picker row that swaps the list for a text field. Never sent anywhere.
pub const CUSTOM_PROVIDER: &str = "__custom__";

type Then = Box<dyn FnOnce(&mut App) + Send>;

/// What outlives a visit to the tab.
#[derive(Default)]
pub struct State {
    pub machines: Vec<Machine>,
    pub availability: HashMap<String, Vec<Availability>>,
    asking: HashSet<String>,
    rechecked: HashMap<String, Instant>,
    rechecking: HashMap<String, usize>,
    /// The last good answer by server and directory, and which read it was.
    kept: HashMap<(String, String), (u64, Vec<AgentAccounts>)>,
    /// Numbers every read, visit and copy, in the order they were made.
    count: u64,
    copied: HashMap<String, u64>,
    /// Why a bot's Auto merge would not move, by bot.
    pub merge_refused: HashMap<String, String>,
    pub tab: Option<Tab>,
    /// Which calls a scene or a test answers itself, or never does, to draw a wait.
    pub hold: Option<fn(&str) -> bool>,
    pub held: Vec<Held>,
}

/// One visit. Gone when the tab leaves the screen, and any reply still out finds it so.
#[derive(Default)]
pub struct Tab {
    visit: u64,
    /// The one server this is about, inside the dialog that installs Dray there.
    only: Option<String>,
    pub server: String,
    cwd: String,
    pub agents: Option<Vec<AgentAccounts>>,
    read: u64,
    busy: bool,
    pub error: Option<String>,
    pub github: Github,
    pub wake: Wake,
    pub form: Option<Form>,
    /// The row asking "Sign out?", as `harness:provider`. One at a time.
    pub confirming: Option<String>,
    pub acp: Acp,
}

#[derive(Default)]
pub struct Github {
    /// `None` until read.
    pub account: Option<Gh>,
    pub error: Option<String>,
    busy: bool,
    read: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Gh {
    Missing,
    Account(Account),
}

#[derive(Default)]
pub struct Wake {
    pub starting: bool,
    pub error: Option<String>,
    try_: u64,
}

/// Agents added over ACP: the registry, and a command of the reader's own.
#[derive(Default)]
pub struct Acp {
    /// The list, with the server it is for.
    registry: Option<(String, Vec<RegistryAgent>)>,
    pub registry_error: Option<String>,
    pub adding: bool,
    pub dialog: bool,
    pub command: TextEdit,
    pub saving: bool,
    pub removing: HashSet<String>,
    pub error: Option<String>,
}

/// Signing one credential in.
pub struct Form {
    pub harness: String,
    pub provider: Option<String>,
    pub typed: TextEdit,
    pub auth: Option<String>,
    pub key: TextEdit,
    pub current_auth: Option<String>,
    /// Redoing a credential in place, as the row that opened this said: some
    /// agents report no method at all, so it cannot be worked out here.
    pub reauth: bool,
    pub options: Vec<AuthOption>,
    /// The provider those options are for, and which ask it was.
    asked: Option<(Option<String>, u64)>,
    /// Which run is opening its terminal.
    pub running: Option<u64>,
    pub run_failed: Option<String>,
    pub width: f32,
}

impl Form {
    pub fn new(harness: &str, provider: Option<String>, current_auth: Option<String>, reauth: bool) -> Form {
        Form {
            harness: harness.into(),
            provider,
            typed: TextEdit::new(""),
            auth: None,
            key: TextEdit::new("").secure(),
            current_auth,
            reauth,
            options: Vec::new(),
            asked: None,
            running: None,
            run_failed: None,
            // As wide as the page draws it, until it has been laid out.
            width: f32::INFINITY,
        }
    }

    /// An agent that lists no providers but takes one by name.
    pub fn name_only(agent: &AgentAccounts) -> bool {
        agent.provider_freeform && agent.providers.is_empty()
    }

    pub fn custom(&self, agent: &AgentAccounts) -> bool {
        self.provider.as_deref() == Some(CUSTOM_PROVIDER) || Form::name_only(agent)
    }

    pub fn effective_provider(&self, agent: &AgentAccounts) -> Option<String> {
        if self.custom(agent) {
            Some(self.typed.text.trim().to_string()).filter(|p| !p.is_empty())
        } else {
            self.provider.clone()
        }
    }

    pub fn picked(&self) -> Option<&AuthOption> {
        self.options.iter().find(|o| Some(&o.id) == self.auth.as_ref())
    }

    pub fn ready(&self, agent: &AgentAccounts) -> bool {
        let Some(picked) = self.picked() else { return false };
        let provider = self.effective_provider(agent).is_some();
        let keyed = !self.key.text.trim().is_empty() && (!Form::name_only(agent) || provider);
        (agent.providers.is_empty() || provider) && (!picked.needs_key || keyed)
    }

    /// Whether this redoes what is in place. Moving off the method in use is a
    /// change, and an agent that names none keeps the row's own word.
    pub fn again(&self) -> bool {
        let same = || self.current_auth.as_ref() == self.picked().map(|p| &p.id);
        self.reauth && (self.current_auth.is_none() || same())
    }

    /// Methods are per provider, so new ones can strand the pick. Falls back to
    /// the method in use, then to the only one there is.
    pub fn land_options(&mut self, options: Vec<AuthOption>) {
        self.options = options;
        let offered = |id: &Option<String>| id.is_some() && self.options.iter().any(|o| Some(&o.id) == id.as_ref());
        if offered(&self.auth) {
            return;
        }
        self.auth = if offered(&self.current_auth) {
            self.current_auth.clone()
        } else {
            match &self.options[..] {
                [only] => Some(only.id.clone()),
                _ => None,
            }
        };
    }
}

impl State {
    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    /// Files an answer for the next visit, unless a newer one is in.
    fn keep(&mut self, key: (String, String), read_no: u64, agents: Vec<AgentAccounts>) {
        let kept = self.kept.entry(key).or_default();
        if kept.0 < read_no {
            *kept = (read_no, agents);
        }
    }

    /// The visit a reply belongs to, if it is still the one on screen.
    fn visit(&mut self, visit: u64) -> Option<&mut Tab> {
        self.tab.as_mut().filter(|t| t.visit == visit)
    }

    pub fn copied(&self, id: &str) -> bool {
        self.copied.contains_key(id)
    }

    /// The agent called `harness` on the tab's server.
    pub fn available(&self, harness: &str) -> Option<&Availability> {
        let list = self.availability.get(&self.tab.as_ref()?.server)?;
        list.iter().find(|a| a.harness == harness)
    }

    /// The agents added there over ACP.
    pub fn added(&self) -> impl Iterator<Item = &Availability> {
        let list = self.tab.as_ref().and_then(|t| self.availability.get(&t.server));
        list.into_iter().flatten().filter(|a| a.acp.is_some())
    }
}

impl Tab {
    /// Drawn in the install dialog, about one server's agents alone.
    pub fn only(&self) -> bool {
        self.only.is_some()
    }

    /// Something is being asked or written, so nothing else may be.
    pub fn busy(&self) -> bool {
        self.busy || self.github.busy || self.wake.starting
    }

    /// The agent the form is for, once its rows are here.
    pub fn signing_in(&self) -> Option<(&Form, &AgentAccounts)> {
        let form = self.form.as_ref()?;
        let agent = self.agents.as_ref()?.iter().find(|a| a.harness == form.harness)?;
        Some((form, agent))
    }

    /// The registry's agents on this server, or `None` while they load.
    pub fn registry(&self) -> Option<&[RegistryAgent]> {
        let (server, list) = self.acp.registry.as_ref()?;
        (*server == self.server).then_some(&list[..])
    }

    /// Where the probes run: a CLI reads its settings from the directory it
    /// starts in. Another server is asked in its own home.
    fn ask_in(&self) -> String {
        if self.server == LOCAL {
            self.cwd.clone()
        } else {
            String::new()
        }
    }
}

pub fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

pub fn tab(app: &mut App) -> Option<&mut Tab> {
    state(app).tab.as_mut()
}

/// The tab came on screen: its own, or in the install dialog about `only`.
pub fn open(app: &mut App, only: Option<&str>) {
    if tab(app).is_some_and(|t| t.only.as_deref() == only) {
        return;
    }
    let session = app.nav.session.as_deref().and_then(|id| app.store.session(id));
    // The task's own directory, else the project a new one would start in.
    let picked = app.store.projects.iter().max_by_key(|p| &p.last_selected);
    let cwd = session
        .map(|s| s.cwd.clone())
        .or_else(|| picked.map(|p| p.path.clone()));
    let cwd = cwd.filter(|_| only.is_none());
    let visit = state(app).next();
    state(app).merge_refused.clear();
    state(app).tab = Some(Tab {
        visit,
        only: only.map(String::from),
        cwd: cwd.unwrap_or_default(),
        ..Tab::default()
    });
    set_server(app, only.unwrap_or(LOCAL));
}

/// It left the screen, unless another of its kind has already come on.
pub fn close(app: &mut App, only: Option<&str>) {
    let held = &mut state(app).tab;
    if held.as_ref().is_some_and(|t| t.only.as_deref() == only) {
        *held = None;
    }
}

/// Moves the tab to another machine and reads everything about it. A cloud
/// machine asleep is woken, once per pick.
pub fn set_server(app: &mut App, server: &str) {
    let asleep = machines::asleep(app, server);
    let state = state(app);
    let Some(tab) = &mut state.tab else { return };
    tab.server = server.into();
    tab.confirming = None;
    tab.acp.removing.clear();
    // That machine's last answer, or a wait. Never the last machine's rows.
    let kept = state.kept.get(&(server.into(), tab.ask_in()));
    tab.agents = kept.map(|(_, agents)| agents.clone());
    tab.github.account = None;
    tab.github.error = None;
    tab.wake.error = None;
    tab.wake.try_ += 1;
    tab.wake.starting = false;
    read_availability(app, server);
    refresh(app);
    if asleep {
        wake(app);
    }
}

/// Reads the rows again: Refresh, the form's way back, the window's return.
pub fn refresh(app: &mut App) {
    read_accounts(app, None);
    read_github(app);
}

fn read_accounts(app: &mut App, then: Option<Then>) {
    let state = state(app);
    let read_no = state.next();
    let Some(tab) = &mut state.tab else { return };
    tab.read = read_no;
    tab.busy = true;
    let (visit, server, cwd) = (tab.visit, tab.server.clone(), tab.ask_in());
    let key = (server.clone(), cwd.clone());
    call_on(
        app,
        &server,
        "agent_accounts",
        json!({ "cwd": cwd }),
        move |app, reply| {
            let next = read_list::<AgentAccounts>(reply);
            let state = self::state(app);
            // The newest asked wins, whichever visit asked it.
            if let Ok(next) = &next {
                state.keep(key, read_no, next.clone());
            }
            let Some(tab) = state.visit(visit) else { return };
            if tab.read == read_no {
                tab.busy = false;
                match next {
                    Ok(next) => {
                        tab.agents = Some(next);
                        tab.error = None;
                    }
                    // The rows stay: a failed refresh says nothing about them.
                    Err(e) => tab.error = Some(e),
                }
            }
            if let Some(then) = then {
                then(app);
            }
        },
    );
}

/// Reads one server's rows for the next visit alone.
fn keep_accounts(app: &mut App, server: &str, cwd: String) {
    let read_no = state(app).next();
    let (key, args) = ((server.to_string(), cwd.clone()), json!({ "cwd": cwd }));
    call_on(app, server, "agent_accounts", args, move |app, reply| {
        if let Ok(next) = read_list(reply) {
            state(app).keep(key, read_no, next);
        }
    });
}

/// `gh` on the picked machine. It keeps both a missing `gh` and a signed-out
/// one for its life, so it is told to look again first.
fn read_github(app: &mut App) {
    let state = state(app);
    let read_no = state.next();
    let Some(tab) = &mut state.tab else { return };
    tab.github.read = read_no;
    tab.github.busy = true;
    let (visit, server) = (tab.visit, tab.server.clone());
    let land = move |app: &mut App, account: Result<Gh, String>| {
        let Some(tab) = self::state(app).visit(visit) else {
            return;
        };
        let github = &mut tab.github;
        if github.read != read_no {
            return;
        }
        github.busy = false;
        match account {
            Ok(account) => {
                github.account = Some(account);
                github.error = None;
            }
            Err(e) => github.error = Some(e),
        }
    };
    let on = server.clone();
    call_on(app, &server, "recheck_gh", json!({}), move |app, reply| {
        match read::<bool>(reply) {
            Ok(false) => land(app, Ok(Gh::Missing)),
            Err(e) => land(app, Err(e)),
            Ok(true) => call_on(app, &on, "get_integrations", json!({}), move |app, reply| {
                let account = read::<Integrations>(reply).map(|view| {
                    Gh::Account(Account {
                        label: "github.com".into(),
                        state: match view.github {
                            Some(_) => AccountState::LoggedIn,
                            None => AccountState::LoggedOut,
                        },
                        detail: view.github.map(|who| who.user_id),
                        ..Account::default()
                    })
                });
                land(app, account);
            }),
        }
    });
}

/// Signs `gh` in, in a terminal. Coming back to the window reads it again.
pub fn sign_in_github(app: &mut App) {
    let Some(tab) = tab(app) else { return };
    tab.github.error = None;
    let (visit, server) = (tab.visit, tab.server.clone());
    launch::gh_login(app, &server, move |app, ran| {
        if let (Some(tab), Err(e)) = (state(app).visit(visit), ran) {
            tab.github.error = Some(e);
        }
    });
}

/// Wakes the picked machine, then reads it.
pub fn wake(app: &mut App) {
    let state = state(app);
    let try_ = state.next();
    let Some(tab) = &mut state.tab else { return };
    tab.wake = Wake {
        starting: true,
        error: None,
        try_,
    };
    let (visit, server) = (tab.visit, tab.server.clone());
    let args = json!({ "id": server });
    call_on(app, LOCAL, "resume_boat", args, move |app, reply| match reply {
        Err(e) => {
            let name = machines::name(app, &server);
            let why = format!("Couldn't start {name}: {}", ui_base::error_text(&e));
            woken(app, visit, try_, Some(why));
        }
        // Its idle time counts from now, and briefly: it was only looked at.
        Ok(_) => call_on(app, &server, "note_woken", json!({ "brief": true }), move |app, _| {
            woken(app, visit, try_, None);
        }),
    });
}

fn woken(app: &mut App, visit: u64, try_: u64, failed: Option<String>) {
    let Some(tab) = state(app).visit(visit).filter(|t| t.wake.try_ == try_) else {
        return;
    };
    let up = failed.is_none().then(|| tab.server.clone());
    tab.wake.starting = false;
    tab.wake.error = failed;
    if let Some(server) = up {
        // Asked as it was picked too, when it was asleep and could not say.
        read_availability(app, &server);
        refresh(app);
    }
}

fn read_availability(app: &mut App, server: &str) {
    let state = state(app);
    if !state.availability.contains_key(server) && !state.asking.contains(server) {
        reread_availability(app, server);
    }
}

/// Asks again which agents are there, keeping the old answer until it lands. A
/// failure is silent: it leaves every agent offered rather than all missing.
pub fn reread_availability(app: &mut App, server: &str) {
    state(app).asking.insert(server.into());
    let on = server.to_string();
    call_on(app, server, "agent_availability", json!({}), move |app, reply| {
        if on == LOCAL
            && let Ok(list) = &reply
        {
            // The composer's notices read the app's own copy.
            app.store.land_agents(list.clone());
        }
        let state = state(app);
        state.asking.remove(&on);
        match read_list::<Availability>(reply) {
            Ok(list) => {
                // One that has gone may be added again, with a Remove that works.
                if let Some(tab) = state.tab.as_mut().filter(|t| t.server == on) {
                    let there = |h: &String| list.iter().any(|a| a.harness == *h);
                    tab.acp.removing.retain(there);
                }
                state.availability.insert(on, list);
            }
            Err(e) => log::warn!("agent_availability: {e}"),
        }
    });
}

/// Has the server look for every agent it said was missing, then asks again.
fn recheck_missing(app: &mut App, server: &str) {
    let state = state(app);
    let list = state.availability.get(server).into_iter().flatten();
    let missing: Vec<_> = list.filter(|a| !a.available).map(|a| a.harness.clone()).collect();
    let soon = state.rechecked.get(server).is_some_and(|at| at.elapsed() < RECHECK_GAP);
    if missing.is_empty() || soon || state.asking.contains(server) {
        return;
    }
    state.rechecked.insert(server.into(), Instant::now());
    state.asking.insert(server.into());
    state.rechecking.insert(server.into(), missing.len());
    for harness in missing {
        let on = server.to_string();
        let args = json!({ "harness": harness });
        call_on(app, server, "recheck_agent", args, move |app, _| {
            let left = self::state(app).rechecking.entry(on.clone()).or_default();
            *left = left.saturating_sub(1);
            if *left == 0 {
                reread_availability(app, &on);
            }
        });
    }
}

/// The window came back. A sign-in in a terminal sends nothing, but coming
/// back is the reader saying it is done.
pub fn focused(app: &mut App) {
    let known: Vec<String> = state(app).availability.keys().cloned().collect();
    for server in known {
        recheck_missing(app, &server);
    }
    if state(app).tab.is_some() {
        refresh(app);
    }
}

pub fn sign_out(app: &mut App, harness: &str, provider: Option<&str>) {
    let args = json!({ "harness": harness, "provider": provider });
    write(app, "sign_out_agent", args, None);
}

/// Makes a change and reads the rows again. `done` runs after that, and only
/// where it took: a key refused as cut short is one paste from being right, so
/// the form keeps it.
fn write(app: &mut App, cmd: &'static str, args: ui_base::Value, done: Option<Then>) {
    let Some(tab) = tab(app) else { return };
    tab.error = None;
    tab.busy = true;
    let (visit, server, cwd) = (tab.visit, tab.server.clone(), tab.ask_in());
    call_on(app, &server.clone(), cmd, args, move |app, reply| {
        let Some(tab) = state(app).visit(visit) else {
            // Left meanwhile. The rows the next visit starts from still moved.
            return keep_accounts(app, &server, cwd);
        };
        tab.busy = false;
        let took = reply.is_ok();
        tab.error = reply.err().map(|e| ui_base::error_text(&e));
        // Read again either way, since a refusal may have cleared what was
        // there. A read that works also wipes the refusal, as it does in React.
        read_accounts(app, done.filter(|_| took));
    });
}

/// Opens the form on a row's credential, or on a new one.
pub fn start_form(app: &mut App, form: Form) {
    let state = state(app);
    let Some(tab) = &mut state.tab else { return };
    tab.form = Some(form);
    // The list goes, and what its own pieces remembered with it.
    let error = tab.acp.error.take();
    tab.acp = Acp {
        error,
        ..Acp::default()
    };
    state.merge_refused.clear();
    read_options(app);
}

/// The form a row opens, on the method it reports.
pub fn form_for(harness: &str, account: &Account) -> Form {
    Form::new(
        harness,
        account.provider.clone(),
        auth_id(account.auth_type.as_deref()).map(String::from),
        account.state == AccountState::LoggedIn,
    )
}

/// The form's way back. Whatever a terminal signed in meanwhile is on the rows
/// the reader is about to look at.
pub fn leave_form(app: &mut App) {
    if let Some(tab) = tab(app) {
        tab.form = None;
    }
    refresh(app);
}

/// Asks for the ways in, where the provider moved since they were last asked.
pub fn read_options(app: &mut App) {
    let state = state(app);
    let ask = state.next();
    let Some(tab) = &mut state.tab else { return };
    let Some(provider) = tab.signing_in().map(|(form, agent)| form.effective_provider(agent)) else {
        return;
    };
    let (visit, server) = (tab.visit, tab.server.clone());
    let Some(form) = &mut tab.form else { return };
    if form.asked.as_ref().is_some_and(|(of, _)| *of == provider) {
        return;
    }
    form.asked = Some((provider.clone(), ask));
    let args = json!({ "harness": form.harness, "provider": provider });
    call_on(app, &server, "agent_auth_options", args, move |app, reply| {
        let form = self::state(app).visit(visit).and_then(|t| t.form.as_mut());
        if let Some(form) = form.filter(|f| f.asked.as_ref().is_some_and(|(_, no)| *no == ask)) {
            form.land_options(read_list(reply).unwrap_or_default());
        }
    });
}

pub fn submit_form(app: &mut App) {
    let Some(tab) = tab(app) else { return };
    let busy = tab.busy();
    let Some((form, agent)) = tab.signing_in() else { return };
    let Some(picked) = form.picked().filter(|p| p.needs_key) else {
        return;
    };
    if busy || !form.ready(agent) {
        return;
    }
    let args = json!({
        "harness": form.harness,
        "provider": form.effective_provider(agent),
        "auth": picked.id,
        "key": form.key.text.as_str(),
    });
    let close = |app: &mut App| {
        if let Some(tab) = self::tab(app) {
            tab.form = None;
        }
    };
    write(app, "add_agent_account", args, Some(Box::new(close)));
}

/// Runs the picked method's command in a terminal.
pub fn run_form(app: &mut App) {
    let Some(tab) = tab(app) else { return };
    let (visit, server, cwd) = (tab.visit, tab.server.clone(), tab.ask_in());
    let Some((form, agent)) = tab.signing_in() else { return };
    let Some(picked) = form.picked() else { return };
    let login = launch::Login {
        harness: form.harness.clone(),
        provider: form.effective_provider(agent),
        auth: picked.id.clone(),
        cwd,
    };
    let run = state(app).next();
    let Some(form) = self::tab(app).and_then(|t| t.form.as_mut()) else {
        return;
    };
    form.run_failed = None;
    form.running = Some(run);
    launch::agent_login(app, &server, login, move |app, ran| {
        let form = state(app).visit(visit).and_then(|t| t.form.as_mut());
        // The form may be another by now, with a run of its own.
        if let Some(form) = form.filter(|f| f.running == Some(run)) {
            form.running = None;
            form.run_failed = ran.err();
        }
    });
}

/// Add agent opened: reads the registry the first time on each server.
pub fn read_registry(app: &mut App) {
    let Some(tab) = tab(app) else { return };
    if tab.registry().is_some() {
        return;
    }
    tab.acp.registry_error = None;
    let (visit, server) = (tab.visit, tab.server.clone());
    let on = server.clone();
    call_on(app, &server, "acp_registry", json!({}), move |app, reply| {
        let list = read_list::<RegistryAgent>(reply);
        if let Ok(list) = &list {
            marks::fetch(app, list.iter().filter_map(|a| a.icon.as_deref()));
        }
        let Some(tab) = state(app).visit(visit).filter(|t| t.server == on) else {
            return;
        };
        match list {
            Ok(list) => tab.acp.registry = Some((on, list)),
            Err(e) => tab.acp.registry_error = Some(e),
        }
    });
}

pub fn add_registry_agent(app: &mut App, id: &str) {
    add_agent(app, "acp_agent_add", json!({ "id": id }), |_, _| {});
}

/// Adds the command typed in the dialog, which stays open where it is refused.
pub fn add_custom_agent(app: &mut App) {
    let Some(tab) = tab(app) else { return };
    let command = tab.acp.command.text.trim().to_string();
    if command.is_empty() || tab.acp.saving {
        return;
    }
    tab.acp.saving = true;
    add_agent(
        app,
        "acp_agent_add_custom",
        json!({ "command": command }),
        |acp, took| {
            acp.saving = false;
            if took {
                acp.dialog = false;
                acp.command = TextEdit::new("");
            }
        },
    );
}

fn add_agent(
    app: &mut App,
    cmd: &'static str,
    args: ui_base::Value,
    done: impl FnOnce(&mut Acp, bool) + Send + 'static,
) {
    let Some(tab) = tab(app) else { return };
    tab.acp.adding = true;
    tab.acp.error = None;
    let (visit, server) = (tab.visit, tab.server.clone());
    let on = server.clone();
    call_on(app, &server, cmd, args, move |app, reply| {
        let refused = reply.err().map(|e| ui_base::error_text(&e));
        if refused.is_none() {
            reread_availability(app, &on);
        }
        if let Some(tab) = state(app).visit(visit) {
            tab.acp.adding = false;
            done(&mut tab.acp, refused.is_none());
            tab.acp.error = refused;
        }
    });
}

/// Takes an added agent off. Its button waits until the section has gone.
pub fn remove_agent(app: &mut App, harness: &str) {
    let Some(tab) = tab(app) else { return };
    tab.acp.removing.insert(harness.into());
    tab.acp.error = None;
    let (visit, server) = (tab.visit, tab.server.clone());
    let id = harness.strip_prefix("acp:").unwrap_or(harness);
    let args = json!({ "id": id });
    let (on, harness) = (server.clone(), harness.to_string());
    call_on(app, &server, "acp_agent_remove", args, move |app, reply| match reply {
        Ok(_) => reread_availability(app, &on),
        Err(e) => {
            if let Some(tab) = state(app).visit(visit) {
                tab.acp.error = Some(ui_base::error_text(&e));
                tab.acp.removing.remove(&harness);
            }
        }
    });
}

/// Lets a bot merge by itself, or stops it. The switch moves once the server's
/// own list says so.
pub fn set_auto_merge(app: &mut App, bot: &str, on: bool) {
    state(app).merge_refused.remove(bot);
    let (id, args) = (bot.to_string(), json!({ "id": bot, "on": on }));
    call_on(app, LOCAL, "set_bot_auto_merge", args, move |app, reply| match reply {
        Ok(_) => app.read(ui_base::store::Read::Bots),
        Err(e) => drop(state(app).merge_refused.insert(id, ui_base::error_text(&e))),
    });
}

/// Copies `text`, and has `id`'s button say so for a moment. A clipboard that
/// refuses it says nothing: no tick is the honest answer.
pub fn copy(app: &mut App, tx: &mut Tx, id: &str, text: &str) {
    let handle = app.handle();
    let id = id.to_string();
    tx.copy_then(text, move |app: &mut App, wrote, _| {
        if let Err(e) = wrote {
            return log::warn!("could not copy: {e:?}");
        }
        let state = state(app);
        let mark = state.next();
        state.copied.insert(id.clone(), mark);
        let Some(handle) = handle else { return };
        std::thread::spawn(move || {
            std::thread::sleep(COPIED);
            handle.update(move |app, _| {
                let copied = &mut self::state(app).copied;
                if copied.get(&id) == Some(&mark) {
                    copied.remove(&id);
                }
            });
        });
    });
}

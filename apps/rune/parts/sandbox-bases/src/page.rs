//! The setup page's own state: a base's setup as it is being edited.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use rune::{Live, TextEdit};
use serde_json::{Value, json};
use ui_base::cloud::{CloudApp, DetectedSetup, EnvEdit, github_slug};
use ui_base::dray_core::byo_boat::{BaseSetup, BoatBase};
use ui_base::dray_core::projects::Project;
use ui_base::servers::LOCAL;
use ui_base::store::server_of_path;
use ui_base::to_task::{BaseFix, base_fix_prompt};
use ui_base::{Action, App};
use ui_signin::Failure;

use crate::model::{self, has_base, same_repo};
use crate::state::{Log, bases, call, parsed, watch};

pub struct Page {
    /// Which opening of the page this is. Every account lists the same repos, so
    /// a reply is matched on this and never on the repo.
    pub opened: u64,
    pub account: String,
    pub repo: String,
    /// The reader's own checkout, by its name.
    pub checkout: Option<String>,
    /// `None` until it is read.
    pub base: Option<Option<BoatBase>>,
    pub branch: String,
    pub runtime: TextEdit,
    pub install: TextEdit,
    pub workspace: Option<String>,
    pub apps: Vec<AppRow>,
    pub env: Vec<EnvRow>,
    /// The fields still holding what was read off the checkout.
    pub detected: BTreeSet<String>,
    revealed: Option<BTreeMap<String, String>>,
    pub shown: HashSet<String>,
    pub open: HashSet<String>,
    /// Build over the base there is, rather than from nothing.
    pub current: bool,
    /// Where the Base pick is drawn, whose menu is as wide as it is.
    pub picker: Live<[f32; 4]>,
    pub pasting: Option<TextEdit>,
    pub busy: bool,
    pub error: Option<Failure>,
    pub log: Option<Log>,
    /// The app a Fix task is starting for.
    pub fixing: Option<String>,
    /// Edited, so what detection says comes too late.
    touched: bool,
    next: u64,
}

pub struct AppRow {
    pub id: u64,
    pub app: CloudApp,
    /// The name being typed, taken when the field is left.
    pub name: TextEdit,
    pub build: TextEdit,
    pub test: TextEdit,
}

pub struct EnvRow {
    pub id: u64,
    pub name: TextEdit,
    pub value: TextEdit,
    /// The value is the server's own, and stays out of here until it is shown.
    pub saved: bool,
}

/// A command field on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Runtime,
    Install,
    Build(u64),
    Test(u64),
}

impl Page {
    pub fn new(opened: u64, account: &str, repo: &str, checkout: Option<String>) -> Page {
        Page {
            opened,
            account: account.into(),
            repo: repo.into(),
            checkout,
            base: None,
            branch: String::new(),
            runtime: TextEdit::default(),
            install: TextEdit::default(),
            workspace: None,
            apps: Vec::new(),
            env: Vec::new(),
            detected: BTreeSet::new(),
            revealed: None,
            shown: HashSet::new(),
            open: HashSet::new(),
            current: false,
            picker: Live::new([0.0; 4]),
            pasting: None,
            busy: false,
            error: None,
            log: None,
            fixing: None,
            touched: false,
            next: 0,
        }
    }

    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub fn has_base(&self) -> bool {
        self.base.iter().flatten().any(has_base)
    }

    /// Neither button does anything before the base is read, or while one of them runs.
    pub fn held(&self) -> bool {
        self.busy || self.base.is_none()
    }

    pub fn failure(&self, path: &str) -> Option<&ui_base::dray_core::byo_boat::AppFailure> {
        self.base
            .as_ref()?
            .as_ref()?
            .failed_apps
            .iter()
            .find(|f| f.path == path)
    }

    pub fn field(&mut self, field: Field) -> Option<&mut TextEdit> {
        match field {
            Field::Runtime => Some(&mut self.runtime),
            Field::Install => Some(&mut self.install),
            Field::Build(id) => self.app(id).map(|a| &mut a.build),
            Field::Test(id) => self.app(id).map(|a| &mut a.test),
        }
    }

    pub fn app(&mut self, id: u64) -> Option<&mut AppRow> {
        self.apps.iter_mut().find(|a| a.id == id)
    }

    pub fn var(&mut self, id: u64) -> Option<&mut EnvRow> {
        self.env.iter_mut().find(|v| v.id == id)
    }

    /// Fills the page from what is saved and what was detected, unless the
    /// reader has begun to edit it.
    fn fill(&mut self, saved: Option<&BaseSetup>, found: Option<&DetectedSetup>) {
        if self.touched {
            return;
        }
        let (setup, detected) = model::with_detected(saved, found);
        self.branch = setup.branch;
        self.runtime = TextEdit::new(setup.runtime);
        self.install = TextEdit::new(setup.install);
        self.workspace = setup.workspace;
        self.detected = detected;
        let first = setup.apps.iter().find(|a| a.enabled).map(|a| a.path.clone());
        self.open = first.into_iter().collect();
        // A row still there keeps its id, and so a field keeps its focus.
        let had: Vec<(String, u64)> = self.apps.drain(..).map(|a| (a.app.path, a.id)).collect();
        for app in setup.apps {
            let id = had.iter().find(|(path, _)| *path == app.path).map(|(_, id)| *id);
            self.push_app(app);
            if let (Some(id), Some(row)) = (id, self.apps.last_mut()) {
                row.id = id;
            }
        }
        let had: Vec<u64> = self.env.drain(..).map(|v| v.id).collect();
        for (i, var) in setup.env.into_iter().enumerate() {
            self.push_var(var);
            if let (Some(id), Some(row)) = (had.get(i), self.env.last_mut()) {
                row.id = *id;
            }
        }
        self.show_values();
    }

    /// Fills a page not read before. What the reader put in while it was blank
    /// stays, over the rest of the saved setup: without the rest, Save would
    /// write blanks over it and drop its secrets. No saved variable goes for a
    /// typed one of its name, which may be half of a longer name:
    /// [`Page::setup`] settles the two.
    fn fill_first(&mut self, saved: Option<&BaseSetup>) {
        let edited = std::mem::take(&mut self.touched);
        let runtime = std::mem::take(&mut self.runtime);
        let install = std::mem::take(&mut self.install);
        let mut apps = std::mem::take(&mut self.apps);
        let mut env = std::mem::take(&mut self.env);
        let open = std::mem::take(&mut self.open);
        self.fill(saved, None);
        if !edited {
            return;
        }
        self.touched = true;
        if !runtime.text.is_empty() {
            self.runtime = runtime;
        }
        if !install.text.is_empty() {
            self.install = install;
        }
        let mut taken: HashSet<String> = self.apps.iter().map(|a| a.app.path.clone()).collect();
        let first = self.apps.len() + 1;
        self.open.clear();
        for mine in &mut apps {
            let was = open.contains(&mine.app.path);
            // A blank page numbers its first app 1, which a saved one may be too.
            let mut free = (first..).map(|n| format!("app-{n}"));
            while !taken.insert(mine.app.path.clone()) {
                mine.app.path = free.next().expect("numbers go on");
            }
            if was {
                self.open.insert(mine.app.path.clone());
            }
        }
        apps.append(&mut self.apps);
        self.apps = apps;
        env.append(&mut self.env);
        self.env = env;
    }

    /// Puts each saved value in its row where it is shown, and takes it out where not.
    fn show_values(&mut self) {
        for row in self.env.iter_mut().filter(|r| r.saved) {
            let on = self.shown.contains(&row.name.text);
            let value = self
                .revealed
                .as_ref()
                .filter(|_| on)
                .and_then(|v| v.get(&row.name.text));
            row.value = TextEdit::new(value.cloned().unwrap_or_default());
        }
    }

    fn push_app(&mut self, app: CloudApp) {
        let row = AppRow {
            id: self.id(),
            name: TextEdit::default(),
            build: TextEdit::new(app.build.clone()),
            test: TextEdit::new(app.test.clone()),
            app,
        };
        self.apps.push(row);
    }

    fn push_var(&mut self, var: EnvEdit) -> u64 {
        let id = self.id();
        self.env.push(EnvRow {
            id,
            name: TextEdit::new(var.name),
            saved: var.value.is_none(),
            value: TextEdit::new(var.value.unwrap_or_default()),
        });
        id
    }

    /// Adds variables, each taking the place of one with its name. Answers the
    /// row a blank one made, or `None` where one was there already.
    pub fn add_env(&mut self, vars: Vec<EnvEdit>) -> Option<u64> {
        self.touched = true;
        let mut blank = None;
        for var in vars {
            match self.env.iter_mut().find(|e| e.name.text == var.name) {
                Some(had) => {
                    had.saved = var.value.is_none();
                    had.value = TextEdit::new(var.value.unwrap_or_default());
                }
                None => {
                    let named = !var.name.is_empty();
                    let id = self.push_var(var);
                    blank = blank.or((!named).then_some(id));
                }
            }
        }
        blank
    }

    pub fn remove_var(&mut self, id: u64) {
        self.touched = true;
        self.env.retain(|v| v.id != id);
    }

    fn free_path(&self) -> String {
        let taken = |path: &String| self.apps.iter().any(|a| a.app.path == *path);
        let mut paths = (self.apps.len() + 1..).map(|n| format!("app-{n}"));
        paths.find(|path| !taken(path)).expect("numbers go on")
    }

    pub fn add_app(&mut self) -> u64 {
        self.touched = true;
        let path = self.free_path();
        self.open.insert(path.clone());
        self.push_app(CloudApp {
            path,
            enabled: true,
            ..CloudApp::default()
        });
        self.next
    }

    /// A field's text changed under the caret.
    pub fn typed(&mut self, field: Field) {
        self.touched = true;
        let mark = match field {
            Field::Runtime => "runtime".into(),
            Field::Install => "install".into(),
            Field::Build(id) | Field::Test(id) => {
                let Some(row) = self.app(id) else { return };
                row.app.build = row.build.text.clone();
                row.app.test = row.test.text.clone();
                let what = if matches!(field, Field::Build(_)) {
                    "build"
                } else {
                    "test"
                };
                format!("{}:{what}", row.app.path)
            }
        };
        self.detected.remove(&mark);
    }

    /// A variable's name takes what a shell does.
    pub fn named_var(&mut self, id: u64) {
        self.touched = true;
        let Some(row) = self.var(id) else { return };
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if !row.name.text.chars().all(word) {
            let caret = row.name.focus;
            let kept: String = row.name.text[..caret].chars().filter(|c| word(*c)).collect();
            row.name.text.retain(word);
            row.name.set_caret(kept.len());
        }
    }

    /// A saved value typed over is the reader's own from then on.
    pub fn typed_var(&mut self, id: u64) {
        self.touched = true;
        if let Some(row) = self.var(id) {
            row.saved = false;
        }
    }

    /// The new app's name, once its field is left with one in it.
    pub fn name_app(&mut self, id: u64) {
        let Some(row) = self.app(id) else { return };
        if row.app.name.is_empty() && !row.name.text.is_empty() {
            row.app.name = row.name.text.clone();
            self.touched = true;
        }
    }

    pub fn enable_app(&mut self, id: u64) {
        self.touched = true;
        if let Some(row) = self.app(id) {
            row.app.enabled = !row.app.enabled;
        }
    }

    pub fn toggle_open(&mut self, path: &str) {
        if !self.open.remove(path) {
            self.open.insert(path.into());
        }
    }

    /// Shows a saved value, or hides it again.
    fn toggle_shown(&mut self, name: &str) {
        if !self.shown.remove(name) {
            self.shown.insert(name.into());
        }
        self.show_values();
    }

    /// The setup as `boat_base_save_setup` takes it.
    ///
    /// The server takes the first of a name, so a blank one ahead of a saved one
    /// would erase its value.
    pub fn setup(&self) -> Value {
        let kept: HashSet<&str> = self
            .env
            .iter()
            .filter(|v| v.saved)
            .map(|v| v.name.text.trim())
            .collect();
        let erases = |v: &EnvRow| !v.saved && v.value.text.is_empty() && kept.contains(v.name.text.trim());
        let env: Vec<Value> = self
            .env
            .iter()
            .filter(|v| !v.name.text.trim().is_empty() && !erases(v))
            .map(|v| json!({ "name": v.name.text.trim(), "value": (!v.saved).then_some(&v.value.text) }))
            .collect();
        let apps: Vec<&CloudApp> = self.apps.iter().map(|a| &a.app).collect();
        json!({
            "branch": self.branch.trim(),
            "runtime": self.runtime.text,
            "install": self.install.text,
            "workspace": self.workspace,
            "apps": apps,
            "env": env,
        })
    }
}

/// The page, while it is still the one that asked.
pub fn page_mut(app: &mut App, opened: u64) -> Option<&mut Page> {
    bases(app).page.as_mut().filter(|p| p.opened == opened)
}

fn checkout<'a>(app: &'a App, repo: &str) -> Option<&'a Project> {
    let of = |p: &&Project| github_slug(p.remote.as_deref()).is_some_and(|slug| same_repo(slug, repo));
    app.store.projects.iter().find(of)
}

/// `repo`'s base in a `boat_bases` reply. One that does not read is an error:
/// taken for no base at all, a save would drop the setup it has.
fn base_of(list: Value, repo: &str) -> Result<Option<BoatBase>, Failure> {
    let all = list.as_array().cloned().unwrap_or_default();
    let mine = |v: &Value| v["repo"].as_str().is_some_and(|r| same_repo(r, repo));
    let found = all.into_iter().find(mine).map(serde_json::from_value).transpose();
    found.map_err(|e| Failure::Said(e.to_string()))
}

/// Opens `repo`'s setup.
pub fn open(app: &mut App, account: &str, repo: &str) {
    let name = checkout(app, repo).map(|p| p.name.clone());
    let held = bases(app);
    let opened = held.number();
    held.page = Some(Page::new(opened, account, repo, name));
    load(app);
}

/// Fills the page: what is saved, then what its checkout or GitHub says in the gaps.
fn load(app: &mut App) {
    let Some(page) = &bases(app).page else { return };
    let (account, of, opened) = (page.account.clone(), page.repo.clone(), page.opened);
    let here = checkout(app, &of).map(|p| p.path.clone());
    call(app, &account, "boat_bases", json!({}), move |app, reply, _| {
        let Some(page) = page_mut(app, opened) else { return };
        let found = match reply.and_then(|list| base_of(list, &of)) {
            Ok(found) => found,
            Err(e) => return page.error = Some(e),
        };
        page.error = None;
        page.current = found.as_ref().is_some_and(has_base);
        let saved = found.as_ref().and_then(|b| b.setup.clone());
        match page.base {
            None => page.fill_first(saved.as_ref()),
            Some(_) => page.fill(saved.as_ref(), None),
        }
        page.base = Some(found);
        let (on, cmd, args) = match here {
            Some(path) => {
                let on = server_of_path(&path).to_string();
                (on, "detect_cloud_setup", json!({ "path": path }))
            }
            None => (LOCAL.into(), "detect_cloud_setup_github", json!({ "repo": of })),
        };
        app.call_to(Some(&on), cmd, args, move |app, reply, _| {
            let found: Option<DetectedSetup> = parsed(reply.map_err(|e| Failure::said(&e)));
            if let (Some(page), Some(found)) = (page_mut(app, opened), found) {
                page.fill(saved.as_ref(), Some(&found));
            }
        });
    });
}

/// The base alone, never the setup being edited: a build's failed apps and
/// status move under the page. One whose first read failed is filled now.
pub fn reread(app: &mut App) {
    let Some(page) = &bases(app).page else { return };
    if page.base.is_none() {
        return load(app);
    }
    let (account, of, opened) = (page.account.clone(), page.repo.clone(), page.opened);
    call(app, &account, "boat_bases", json!({}), move |app, reply, _| {
        let found = reply.and_then(|list| base_of(list, &of));
        if let (Some(page), Ok(found)) = (page_mut(app, opened), found) {
            page.base = Some(found);
        }
    });
}

pub fn close(app: &mut App) {
    bases(app).page = None;
}

pub fn reveal(app: &mut App, name: &str) {
    let Some(page) = &mut bases(app).page else { return };
    if page.revealed.is_some() {
        return page.toggle_shown(name);
    }
    let (account, opened, name) = (page.account.clone(), page.opened, name.to_string());
    let args = json!({ "repo": page.repo });
    call(app, &account, "boat_base_reveal", args, move |app, reply, _| {
        if let Some(page) = page_mut(app, opened) {
            page.revealed = Some(parsed(reply).unwrap_or_default());
            page.toggle_shown(&name);
        }
    });
}

/// Saves the setup, and builds the base from it where `build` is asked for.
pub fn save(app: &mut App, build: bool) {
    let Some(page) = &mut bases(app).page else { return };
    if page.held() {
        return;
    }
    page.busy = true;
    page.error = None;
    let (account, repo, current) = (page.account.clone(), page.repo.clone(), page.current);
    let opened = page.opened;
    let args = json!({ "repo": repo, "setup": page.setup() });
    let ended = move |app: &mut App, reply: &Result<Value, Failure>| {
        let Some(page) = page_mut(app, opened) else {
            return false;
        };
        page.busy = false;
        page.error = reply.as_ref().err().cloned();
        reply.is_ok()
    };
    let of = account.clone();
    call(app, &account, "boat_base_save_setup", args, move |app, reply, _| {
        if !build || reply.is_err() {
            if ended(app, &reply) {
                close(app);
            }
            return;
        }
        let args = json!({ "repo": repo, "current": current });
        let account = of.clone();
        call(app, &of, "boat_base_build", args, move |app, reply, _| {
            let built = reply.is_ok();
            if ended(app, &reply) {
                close(app);
                watch(app, &account, &repo);
            } else if built && bases(app).accounts.contains_key(&account) {
                // Gone back to the list while it was asked for: its dialog comes up there.
                watch(app, &account, &repo);
            }
        });
    });
}

/// Fix on a failed app: a task on This Mac in the repo's checkout, cloned into
/// `~/dray` where there is none, told how to mend the base.
pub fn fix(app: &mut App, id: u64) {
    let Some(account) = bases(app).page.as_ref().map(|p| p.account.clone()) else {
        return;
    };
    let server = app.cloud.boat_key_server(&account);
    let Some(page) = &mut bases(app).page else { return };
    let Some(row) = page.app(id).map(|r| r.app.clone()) else {
        return;
    };
    let Some(failed) = page.failure(&row.path).cloned() else {
        return;
    };
    page.fixing = Some(row.path.clone());
    page.error = None;
    let (repo, opened) = (page.repo.clone(), page.opened);
    let machine = (server != LOCAL).then(|| app.machines.servers.name(&server));
    let prompt = base_fix_prompt(&BaseFix {
        repo: &repo,
        name: &row.name,
        path: &row.path,
        build: &row.build,
        error: &failed.error,
        log: failed.log.as_deref().is_some_and(|l| !l.is_empty()),
        machine: machine.as_deref(),
    });
    let remote = format!("github.com/{repo}").to_lowercase();
    // The task runs on this machine wherever the base is.
    let held = |p: &&Project| {
        server_of_path(&p.path) == LOCAL && p.remote.as_deref().is_some_and(|r| r.to_lowercase() == remote)
    };
    if let Some(cwd) = app.store.projects.iter().find(held).map(|p| p.path.clone()) {
        return start_fix(app, opened, cwd, prompt);
    }
    let had: HashSet<String> = app.store.projects.iter().map(|p| p.path.clone()).collect();
    let args = json!({ "slug": repo });
    app.call("clone_github_repo", args, move |app, reply, _| {
        let made = match reply {
            Ok(list) => {
                app.land_projects(LOCAL, list);
                let of =
                    |p: &&Project| server_of_path(&p.path) == LOCAL && p.remote.as_deref() == Some(remote.as_str());
                let all = &app.store.projects;
                let made = all.iter().find(|p| !had.contains(&p.path) && of(p));
                let made = made.or_else(|| all.iter().find(of)).map(|p| p.path.clone());
                made.ok_or_else(|| "The checkout was made but is not in the project list.".into())
            }
            Err(e) => Err(format!(
                "Could not clone {repo} into ~/dray: {}",
                ui_base::error_text(&e)
            )),
        };
        match made {
            Ok(cwd) => start_fix(app, opened, cwd, prompt),
            Err(e) => fix_failed(app, opened, e),
        }
    });
}

/// Fix stays off until the server answers, so a second click starts no second task.
fn start_fix(app: &mut App, opened: u64, cwd: String, prompt: String) {
    app.start_task(cwd, prompt, move |app, made, tx| match made {
        Ok(session) => {
            page_mut(app, opened).into_iter().for_each(|p| p.fixing = None);
            app.act(Action::Open(session), tx);
        }
        Err(e) => fix_failed(app, opened, e),
    });
}

fn fix_failed(app: &mut App, opened: u64, why: String) {
    if let Some(page) = page_mut(app, opened) {
        page.fixing = None;
        page.error = Some(Failure::Said(format!("Error: {why}")));
    }
}

#[cfg(test)]
mod tests;

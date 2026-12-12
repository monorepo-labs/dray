//! `dray sandbox`: Settings › Sandboxes for an agent (#2015). Every verb goes
//! through the commands the page itself calls, so the CLI and the page can
//! never disagree on what a base is; this file only reads a verb, merges a
//! setup change, and answers the page's own JSON.

use dray_proto::{Response, SandboxRequest, SandboxSetupChange};
use serde_json::{json, Value};

use super::{BaseApp, BaseSetup, BoatBase, EnvSave, SetupSave};
use crate::cloud_setup::DetectedSetup;

/// The one provider today; a verb naming another is refused by name.
const PROVIDERS: [(&str, &str); 1] = [("boat", "Boat")];

/// Answers one `dray sandbox` verb.
pub async fn answer(request: SandboxRequest) -> Response {
    match run(request).await {
        Ok(data) => Response::Sandbox { data },
        Err(message) => Response::error(message),
    }
}

/// What a Boat command answered, as JSON. They are all plain data, so a
/// failure here would be a bug, and reads as null.
fn data<T: serde::Serialize>(answer: &T) -> Value {
    serde_json::to_value(answer).unwrap_or_default()
}

async fn run(request: SandboxRequest) -> Result<Value, String> {
    match request {
        SandboxRequest::Status => status().await,
        SandboxRequest::Connect { provider, key } => {
            provider_of(&provider)?;
            Ok(data(&super::boat_connect(key, None).await?))
        }
        SandboxRequest::Disconnect { provider } => {
            provider_of(&provider)?;
            super::boat_disconnect(None).await?;
            Ok(json!({ "connected": false }))
        }
        SandboxRequest::SignInStart { agent } => Ok(data(&super::boat_sign_in_start(agent, None).await?)),
        SandboxRequest::SignInProgress => Ok(data(&super::boat_sign_in_progress(None).await?)),
        SandboxRequest::SignInCode { code } => {
            super::boat_sign_in_code(code, None).await?;
            Ok(Value::Null)
        }
        SandboxRequest::SignInCancel => {
            super::boat_sign_in_cancel(None).await?;
            Ok(Value::Null)
        }
        SandboxRequest::Show { repo } => Ok(data(&base(&repo).await?)),
        SandboxRequest::Detect { repo, save } => detect(&repo, save).await,
        SandboxRequest::Set { repo, change } => set(&repo, change).await,
        SandboxRequest::Build { repo, fresh } => {
            // A build runs what is saved, so a base with no setup is refused
            // there; saying so here names the cure.
            if base(&repo).await?.setup.is_none() {
                return Err(format!("{repo} has no setup yet. `dray sandbox base detect {repo} --save` saves one."));
            }
            Ok(data(&super::boat_base_build(repo, !fresh, None).await?))
        }
        SandboxRequest::Cancel { repo } => Ok(data(&super::boat_base_cancel(repo, None).await?)),
        SandboxRequest::Remove { repo } => {
            super::boat_base_delete(repo, None).await?;
            Ok(Value::Null)
        }
        SandboxRequest::Log { repo, app } => log(&repo, app).await,
    }
}

/// A failed step's full output, with the step's name: `app` by its path.
async fn log(repo: &str, app: Option<String>) -> Result<Value, String> {
    let current = base(repo).await?;
    let (name, key) = match app {
        Some(path) => {
            let path = path.trim().trim_end_matches('/');
            let path = if path.is_empty() { "." } else { path };
            let failed = current.failed_apps.iter().find(|f| f.path == path).ok_or_else(|| format!("{path} didn't fail in the last build."))?;
            let key = failed.log.clone().ok_or_else(|| format!("No log of {path} was kept."))?;
            (current.steps.iter().find(|s| s.log.as_deref() == Some(&key)).map(|s| s.name.clone()), key)
        }
        None => {
            let step = current.steps.iter().find(|s| s.log.is_some()).ok_or("The last build kept no log: no step of it failed.")?;
            (Some(step.name.clone()), step.log.clone().unwrap_or_default())
        }
    };
    let text = super::boat_base_log(repo.to_string(), Some(key.clone()), None).await?;
    Ok(json!({ "step": name, "log": key, "text": text }))
}

fn provider_of(name: &str) -> Result<&'static str, String> {
    PROVIDERS
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(name))
        .map(|(id, _)| *id)
        .ok_or_else(|| format!("no sandbox provider {name}. One is supported: boat."))
}

async fn status() -> Result<Value, String> {
    let account = super::boat_account(None).await;
    let (sign_ins, bases) = if account.connected {
        (super::boat_sign_ins(None).await.ok(), super::boat_bases(None).await?)
    } else {
        (None, Vec::new())
    };
    let bases: Vec<Value> = bases
        .iter()
        .map(|b| {
            json!({
                "repo": b.repo,
                "status": b.status,
                "builtAt": b.built_at,
                "setUp": b.setup.is_some(),
                "failedApps": b.failed_apps.len(),
                "cancelledAt": b.cancelled_at,
            })
        })
        .collect();
    Ok(json!({
        "providers": [{ "id": PROVIDERS[0].0, "name": PROVIDERS[0].1, "account": account }],
        "signIns": sign_ins,
        "bases": bases,
    }))
}

/// `repo`'s base, or a fresh one with nothing saved: every repo has a base
/// to set up, as every project on the page has a row.
async fn base(repo: &str) -> Result<BoatBase, String> {
    let bases = super::boat_bases(None).await?;
    Ok(bases.into_iter().find(|b| b.repo.eq_ignore_ascii_case(repo)).unwrap_or_else(|| BoatBase {
        repo: repo.to_string(),
        status: super::BaseStatus::Setup,
        setup: None,
        steps: Vec::new(),
        sandbox: None,
        snapshot: None,
        kept: None,
        kept_at: None,
        built_at: None,
        error: None,
        dray: None,
        job: None,
        auto: None,
        auto_from: None,
        failed_apps: Vec::new(),
        cancelled_at: None,
        logins_due: false,
    }))
}

/// `repo`'s setup read off a checkout of it on this machine, else off GitHub.
async fn detected(repo: &str) -> Result<(DetectedSetup, String), String> {
    match crate::cloud_setup::checkout_of(repo).await {
        Some(path) => Ok((crate::cloud_setup::detect_cloud_setup(path.clone()).await?, path)),
        None => Ok((crate::cloud_setup::detect_cloud_setup_github(repo.to_string()).await?, "GitHub".into())),
    }
}

/// `saved` with what detection found filling what it leaves empty: the page's
/// `withDetected`, so a CLI save and a page save start from the same setup.
fn merged(saved: Option<&BaseSetup>, found: &DetectedSetup) -> BaseSetup {
    let mut setup = saved.cloned().unwrap_or_default();
    let fill = |mine: &mut String, theirs: &Option<String>| {
        if mine.trim().is_empty() {
            *mine = theirs.clone().unwrap_or_default();
        }
    };
    fill(&mut setup.runtime, &found.runtime);
    fill(&mut setup.install, &found.install);
    if setup.workspace.is_none() {
        setup.workspace = found.workspace.clone();
    }
    for app in &found.apps {
        match setup.apps.iter_mut().find(|a| a.path == app.path) {
            Some(have) => {
                fill(&mut have.build, &app.build);
                fill(&mut have.test, &app.test);
            }
            None => setup.apps.push(BaseApp {
                name: app.name.clone(),
                path: app.path.clone(),
                enabled: app.build.is_some() || app.test.is_some(),
                build: app.build.clone().unwrap_or_default(),
                test: app.test.clone().unwrap_or_default(),
            }),
        }
    }
    setup
}

fn save_of(setup: BaseSetup, env: Vec<EnvSave>) -> SetupSave {
    SetupSave {
        branch: setup.branch,
        runtime: setup.runtime,
        install: setup.install,
        workspace: setup.workspace,
        apps: setup.apps,
        env,
    }
}

/// Saved names keep their values: `value` none is the page's "keep".
fn kept_env(setup: &BaseSetup) -> Vec<EnvSave> {
    setup.env.iter().map(|name| EnvSave { name: name.clone(), value: None }).collect()
}

async fn detect(repo: &str, save: bool) -> Result<Value, String> {
    let (found, from) = detected(repo).await?;
    let current = base(repo).await?;
    let saved = current.setup.as_ref();
    // Names the repo's env example lists that the setup has no value for:
    // values are the reader's to give, so detection never saves one.
    let missing: Vec<&String> = found.env.iter().filter(|n| !saved.is_some_and(|s| s.env.contains(n))).collect();
    let mut answer = json!({ "detected": found, "from": from, "envMissing": missing });
    if save {
        let next = merged(saved, &found);
        let env = kept_env(&next);
        answer["base"] = data(&super::boat_base_save_setup(repo.to_string(), save_of(next, env), None).await?);
    }
    Ok(answer)
}

async fn set(repo: &str, change: SandboxSetupChange) -> Result<Value, String> {
    let current = base(repo).await?;
    let mut setup = match current.setup {
        Some(setup) => setup,
        // A first `set` starts where the page would: from what detection finds.
        None => match detected(repo).await {
            Ok((found, _)) => merged(None, &found),
            Err(_) => BaseSetup::default(),
        },
    };
    let mut env = kept_env(&setup);
    apply(&mut setup, &mut env, change)?;
    let saved = super::boat_base_save_setup(repo.to_string(), save_of(setup, env), None).await?;
    Ok(data(&saved))
}

/// Applies `change` to `setup` and its env, refusing what the page would not
/// let a person type.
fn apply(setup: &mut BaseSetup, env: &mut Vec<EnvSave>, change: SandboxSetupChange) -> Result<(), String> {
    if let Some(branch) = change.branch {
        setup.branch = branch.trim().to_string();
    }
    if let Some(runtime) = change.runtime {
        setup.runtime = runtime.trim().to_string();
    }
    if let Some(install) = change.install {
        setup.install = install.trim().to_string();
    }
    for app in change.apps {
        let path = app.path.trim().trim_end_matches('/').to_string();
        let path = if path.is_empty() { ".".to_string() } else { path };
        if app.remove {
            let before = setup.apps.len();
            setup.apps.retain(|a| a.path != path);
            if setup.apps.len() == before {
                return Err(format!("no app at {path}."));
            }
            continue;
        }
        let at = match setup.apps.iter().position(|a| a.path == path) {
            Some(at) => at,
            None => {
                let name = app.name.clone().unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path).to_string());
                setup.apps.push(BaseApp { name, path: path.clone(), enabled: true, build: String::new(), test: String::new() });
                setup.apps.len() - 1
            }
        };
        let have = &mut setup.apps[at];
        if let Some(name) = app.name {
            have.name = name;
        }
        if let Some(enabled) = app.enabled {
            have.enabled = enabled;
        }
        if let Some(build) = app.build {
            have.build = build.trim().to_string();
        }
        if let Some(test) = app.test {
            have.test = test.trim().to_string();
        }
    }
    for var in change.env {
        let name = var.name.trim().to_string();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("{name:?} isn't an env var name: letters, digits and _."));
        }
        env.retain(|e| e.name != name);
        if !var.remove {
            env.push(EnvSave { name, value: var.value });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_setup::DetectedApp;
    use dray_proto::{SandboxAppChange, SandboxEnvChange};

    fn app(path: &str, build: &str) -> BaseApp {
        BaseApp { name: path.into(), path: path.into(), enabled: true, build: build.into(), test: String::new() }
    }

    /// What is saved wins; detection fills only what is empty, and adds the
    /// apps the setup lacks.
    #[test]
    fn detection_fills_what_the_setup_leaves_empty() {
        let saved = BaseSetup { install: "make deps".into(), apps: vec![app("web", "")], ..Default::default() };
        let found = DetectedSetup {
            runtime: Some("Node".into()),
            install: Some("pnpm install".into()),
            apps: vec![
                DetectedApp { name: "web".into(), path: "web".into(), build: Some("pnpm build".into()), test: None },
                DetectedApp { name: "api".into(), path: "api".into(), build: None, test: Some("cargo test".into()) },
            ],
            ..Default::default()
        };
        let next = merged(Some(&saved), &found);
        assert_eq!((next.runtime.as_str(), next.install.as_str()), ("Node", "make deps"));
        assert_eq!(next.apps[0].build, "pnpm build");
        assert_eq!((next.apps[1].path.as_str(), next.apps[1].enabled), ("api", true));
    }

    #[test]
    fn a_change_sets_adds_and_removes() {
        let mut setup = BaseSetup { apps: vec![app("web", "pnpm build"), app("old", "x")], env: vec!["KEEP".into()], ..Default::default() };
        let mut env = kept_env(&setup);
        let change = SandboxSetupChange {
            install: Some(" sudo apt-get install -y libfoo && pnpm install ".into()),
            apps: vec![
                SandboxAppChange { path: "web/".into(), enabled: Some(false), ..Default::default() },
                SandboxAppChange { path: "old".into(), remove: true, ..Default::default() },
                SandboxAppChange { path: "crates/core".into(), build: Some("cargo build".into()), ..Default::default() },
            ],
            env: vec![SandboxEnvChange { name: "TOKEN".into(), value: Some("v".into()), remove: false }],
            ..Default::default()
        };
        apply(&mut setup, &mut env, change).unwrap();
        assert_eq!(setup.install, "sudo apt-get install -y libfoo && pnpm install");
        let apps: Vec<(&str, bool, &str)> = setup.apps.iter().map(|a| (a.path.as_str(), a.enabled, a.build.as_str())).collect();
        assert_eq!(apps, [("web", false, "pnpm build"), ("crates/core", true, "cargo build")]);
        assert_eq!(setup.apps[1].name, "core");
        let names: Vec<(&str, Option<&str>)> = env.iter().map(|e| (e.name.as_str(), e.value.as_deref())).collect();
        assert_eq!(names, [("KEEP", None), ("TOKEN", Some("v"))]);

        let gone = SandboxSetupChange { apps: vec![SandboxAppChange { path: "nope".into(), remove: true, ..Default::default() }], ..Default::default() };
        assert!(apply(&mut setup, &mut env, gone).is_err());
        let bad = SandboxSetupChange { env: vec![SandboxEnvChange { name: "A-B".into(), ..Default::default() }], ..Default::default() };
        assert!(apply(&mut setup, &mut env, bad).is_err());
    }
}

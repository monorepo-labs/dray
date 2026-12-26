//! `dray sandbox`: Settings › Sandboxes for an agent (#2015). Every verb goes
//! through the commands the page itself calls, so the CLI and the page can
//! never disagree on what a base is; this file only reads a verb, picks the
//! account it acts on, merges a setup change, and answers the page's own JSON.

use std::time::{Duration, Instant};

use dray_proto::{PluginRequest, Response, SandboxCall, SandboxRequest, SandboxSetupChange};
use serde_json::{json, Value};

use super::sandbox::{Account, Provider};
use super::{BaseApp, BaseSetup, BoatAccount, BoatBase, EnvSave, SetupSave};
use crate::cloud_setup::DetectedSetup;

/// Answers one `dray plugin` verb. A tracker's check is [`crate::issues::plugin::check`]'s.
pub async fn answer_plugin(request: PluginRequest) -> Response {
    super::plugin::ensure_loaded().await;
    let done = match request {
        PluginRequest::Add { source } => super::plugin::add(&source).await.map(|p| data(&p)),
        PluginRequest::List => Ok(data(&super::plugin::every().into_iter().map(super::plugin::SandboxPlugin::from).collect::<Vec<_>>())),
        PluginRequest::Remove { id } => {
            let id = id.trim().to_ascii_lowercase();
            super::plugin_remove(id.clone()).await.map(|()| json!({ "id": id }))
        }
        PluginRequest::Listing { name } => super::market::listing(&name).await.map(|l| data(&l)),
        PluginRequest::Check { source, fields, write_to } => {
            crate::issues::plugin::check::check(&source, fields, write_to.as_deref()).await.map(|r| data(&r))
        }
    };
    match done {
        Ok(data) => Response::Plugin { data },
        Err(message) => Response::error(message),
    }
}

/// Answers one `dray sandbox` verb.
pub async fn answer(call: SandboxCall) -> Response {
    match run(call.verb, call.account).await {
        Ok(data) => Response::Sandbox { data },
        Err(message) => Response::error(message),
    }
}

/// What a Boat command answered, as JSON. They are all plain data, so a
/// failure here would be a bug, and reads as null.
fn data<T: serde::Serialize>(answer: &T) -> Value {
    serde_json::to_value(answer).unwrap_or_default()
}

async fn run(request: SandboxRequest, named: Option<String>) -> Result<Value, String> {
    super::plugin::ensure_loaded().await;
    let named = named.as_deref().map(str::trim).filter(|n| !n.is_empty());
    // Every verb but these acts on one account, named or the only one.
    let id = match &request {
        SandboxRequest::Status | SandboxRequest::Connect { .. } | SandboxRequest::Disconnect { .. } => None,
        // With nothing held these would act on Boat and say to connect Boat,
        // which reads as the only provider there is.
        SandboxRequest::SignInStart { .. } | SandboxRequest::Build { .. } if named.is_none() && super::conns().await.is_empty() => {
            return Err(format!("No sandbox account is connected here. `dray sandbox connect <provider>` connects one: {}.", provider_ids()));
        }
        _ => Some(account_for(named, None).await?.id()),
    };
    match request {
        SandboxRequest::Status => status(named).await,
        SandboxRequest::Connect { provider, key, add } => connect(provider_of(&provider)?, key, add, named).await,
        SandboxRequest::Disconnect { provider } => {
            let account = account_for(named, Some(provider_of(&provider)?)).await?;
            let label = label_of(account).await;
            super::boat_disconnect(Some(account.id())).await?;
            Ok(json!({ "connected": false, "id": account.id(), "label": label }))
        }
        SandboxRequest::SignInStart { agent } => Ok(data(&super::boat_sign_in_start(agent, id).await?)),
        SandboxRequest::SignInProgress => Ok(data(&super::boat_sign_in_progress(id).await?)),
        SandboxRequest::SignInCode { code } => {
            super::boat_sign_in_code(code, id).await?;
            Ok(Value::Null)
        }
        SandboxRequest::SignInCancel => {
            super::boat_sign_in_cancel(id).await?;
            Ok(Value::Null)
        }
        SandboxRequest::Show { repo } => Ok(data(&base(&repo, &id).await?)),
        SandboxRequest::Detect { repo, save } => detect(&repo, save, &id).await,
        SandboxRequest::Set { repo, change } => set(&repo, change, &id).await,
        SandboxRequest::Build { repo, fresh } => {
            // A build runs what is saved, so a base with no setup is refused
            // there; saying so here names the cure.
            if base(&repo, &id).await?.setup.is_none() {
                return Err(format!("{repo} has no setup yet. `dray sandbox base detect {repo} --save` saves one."));
            }
            Ok(data(&super::boat_base_build(repo, !fresh, id).await?))
        }
        SandboxRequest::Cancel { repo } => Ok(data(&super::boat_base_cancel(repo, id).await?)),
        SandboxRequest::Remove { repo } => {
            super::boat_base_delete(repo, id).await?;
            Ok(Value::Null)
        }
        SandboxRequest::Log { repo, app } => log(&repo, app, &id).await,
    }
}

/// A failed step's full output, with the step's name: `app` by its path.
async fn log(repo: &str, app: Option<String>, id: &Option<String>) -> Result<Value, String> {
    let current = base(repo, id).await?;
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
    let text = super::boat_base_log(repo.to_string(), Some(key.clone()), id.clone()).await?;
    Ok(json!({ "step": name, "log": key, "text": text }))
}

/// Any provider Settings › Sandboxes connects, by its id or its name.
fn provider_of(name: &str) -> Result<Provider, String> {
    let name = name.trim();
    Provider::all()
        .into_iter()
        .find(|p| p.id().eq_ignore_ascii_case(name) || p.label().eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("no sandbox provider {name}. There are {}.", provider_ids()))
}

fn provider_ids() -> String {
    Provider::all().into_iter().map(Provider::id).collect::<Vec<_>>().join(", ")
}

/// One account this server holds, named as Settings names it.
#[derive(Clone)]
struct Named {
    account: Account,
    checked: BoatAccount,
    /// Its org, else who the key is, else its provider; a second answering
    /// the same is numbered: "Dray 2".
    name: String,
    /// The provider, with the name only where two share it: "Boat · Dray 2".
    label: String,
}

/// The app's `sandboxNames` and `sandboxLabel`, over this server's accounts
/// in its own order, which is the app's. The app numbers across every server
/// it reads, so a name here can differ there where two servers hold keys.
fn names_of(held: Vec<(Account, BoatAccount)>) -> Vec<Named> {
    let mut seen: Vec<(Provider, String)> = Vec::new();
    let named: Vec<(Account, BoatAccount, String)> = held
        .into_iter()
        .map(|(account, checked)| {
            let base = checked.org.clone().or_else(|| checked.login.clone()).unwrap_or_else(|| account.provider.label().to_string());
            seen.push((account.provider, base.clone()));
            let n = seen.iter().filter(|(p, b)| *p == account.provider && *b == base).count();
            let name = if n == 1 { base } else { format!("{base} {n}") };
            (account, checked, name)
        })
        .collect();
    let shared = |p: Provider| named.iter().filter(|(a, ..)| a.provider == p).count() > 1;
    named
        .iter()
        .map(|(account, checked, name)| Named {
            account: *account,
            checked: checked.clone(),
            name: name.clone(),
            label: if shared(account.provider) { format!("{} · {name}", account.provider.label()) } else { account.provider.label().to_string() },
        })
        .collect()
}

/// The names last read, kept a minute: naming needs every key checked with
/// its provider, and a sign-in or build being followed asks every few seconds.
static NAMES: std::sync::Mutex<Option<(Instant, Vec<Named>)>> = std::sync::Mutex::new(None);

async fn names(fresh: bool) -> Vec<Named> {
    let held: Vec<Account> = super::conns().await.into_iter().map(|c| c.account).collect();
    if !fresh {
        let kept = NAMES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some((at, kept)) = kept {
            if at.elapsed() < Duration::from_secs(60) && kept.iter().map(|n| n.account).eq(held.iter().copied()) {
                return kept;
            }
        }
    }
    let checked = super::sandbox_accounts().await;
    let all = names_of(
        checked
            .into_iter()
            .filter_map(|s| Account::parse(&s.id).map(|a| (a, s.account)))
            .collect(),
    );
    *NAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), all.clone()));
    all
}

async fn label_of(account: Account) -> String {
    names(false).await.into_iter().find(|n| n.account == account).map_or_else(|| account.provider.label().to_string(), |n| n.label)
}

/// "Boat · Dray (boat) and Boat · Dray 2 (boat-1a2b3c4d)".
fn listing(all: &[&Named]) -> String {
    let each: Vec<String> = all.iter().map(|n| format!("{} ({})", n.label, n.account.id())).collect();
    match each.as_slice() {
        [] => "none".into(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The account `named` names, by id, label or name; with none named, the
/// only one this server holds (on `provider`, where given), else the only
/// Boat one, as every verb meant before there were several. None held is
/// the provider's first, whose verbs then say to connect it. `connect`
/// alone may name an id not held, which it then holds.
async fn account_for(named: Option<&str>, provider: Option<Provider>) -> Result<Account, String> {
    account_named(named, provider, false).await
}

async fn account_named(named: Option<&str>, provider: Option<Provider>, unheld_ok: bool) -> Result<Account, String> {
    let on = |a: &Account| provider.is_none_or(|p| a.provider == p);
    if let Some(n) = named {
        if let Some(a) = Account::parse(&n.to_ascii_lowercase()) {
            if let Some(p) = provider.filter(|p| *p != a.provider) {
                return Err(format!("{n} is a {} account, not {}.", a.provider.label(), p.label()));
            }
            let held: Vec<Account> = super::conns().await.into_iter().map(|c| c.account).collect();
            if let Some(a) = by_id(a, &held, unheld_ok) {
                return Ok(a);
            }
        }
        let all = names(false).await;
        let found: Vec<&Named> =
            all.iter().filter(|x| on(&x.account) && (x.label.eq_ignore_ascii_case(n) || x.name.eq_ignore_ascii_case(n))).collect();
        return match found.as_slice() {
            [one] => Ok(one.account),
            [] => Err(format!("No sandbox account {n} here. Held: {}.", listing(&all.iter().filter(|x| on(&x.account)).collect::<Vec<_>>()))),
            many => Err(format!("{n} names {} accounts: {}. Name one by its id.", many.len(), listing(many))),
        };
    }
    let held: Vec<Account> = super::conns().await.into_iter().map(|c| c.account).filter(|a| on(a)).collect();
    match only(&held, provider) {
        Ok(a) => Ok(a),
        Err(several) => {
            let all = names(false).await;
            let these: Vec<&Named> = all.iter().filter(|x| several.contains(&x.account)).collect();
            Err(format!("This server holds {}. Name one with --account.", listing(&these)))
        }
    }
}

/// The account id `a` names on this server: itself where held. A bare
/// provider id is also how `ls` names a provider's only account, whatever
/// its slot, so it means that one, or the first slot where none is held.
/// `None` sends the name on to be matched as a name, and refused there.
fn by_id(a: Account, held: &[Account], unheld_ok: bool) -> Option<Account> {
    let on: Vec<Account> = held.iter().copied().filter(|h| h.provider == a.provider).collect();
    match (held.contains(&a), a.slot, on.as_slice()) {
        (true, ..) => Some(a),
        (false, 0, [one]) => Some(*one),
        (false, 0, []) => Some(a),
        (false, 0, _) => None,
        (false, ..) => unheld_ok.then_some(a),
    }
}

/// The account a verb naming none acts on, or the several it could mean.
fn only(held: &[Account], provider: Option<Provider>) -> Result<Account, Vec<Account>> {
    match held {
        [] => Ok(Account::first(provider.unwrap_or(Provider::Boat))),
        [one] => Ok(*one),
        many => {
            let boat: Vec<Account> = many.iter().copied().filter(|a| a.provider == Provider::Boat).collect();
            match (provider, boat.as_slice()) {
                (None, [one]) => Ok(*one),
                _ => Err(many.to_vec()),
            }
        }
    }
}

/// Connects `key`: as another account with `add`, else on the account
/// named, else on the provider's only one, else as its first.
async fn connect(provider: Provider, key: String, add: bool, named: Option<&str>) -> Result<Value, String> {
    let held: Vec<Account> = super::conns().await.into_iter().map(|c| c.account).filter(|a| a.provider == provider).collect();
    let (id, checked) = match (add, named, held.as_slice()) {
        (false, Some(n), _) => {
            let id = account_named(Some(n), Some(provider), true).await?.id();
            (id.clone(), super::boat_connect(key, Some(id)).await?)
        }
        (false, None, [one]) => (one.id(), super::boat_connect(key, Some(one.id())).await?),
        (false, None, [_, _, ..]) => {
            let all = names(false).await;
            let these: Vec<&Named> = all.iter().filter(|x| held.contains(&x.account)).collect();
            return Err(format!("This server holds {}. Name the one to connect with --account, or pass --add for another.", listing(&these)));
        }
        // The server picks a new account's id: the provider's first while free,
        // or the one this key held before, so its bases come back with it.
        _ => {
            let added = super::sandbox_add(key, provider.id().to_string()).await?;
            (added.id, added.account)
        }
    };
    let label = names(true).await.into_iter().find(|n| n.account.id() == id).map(|n| n.label);
    let mut answer = data(&checked);
    answer["id"] = json!(id);
    answer["label"] = json!(label.unwrap_or_else(|| provider.label().to_string()));
    Ok(answer)
}

/// One base's line in a listing.
fn summary(b: &BoatBase) -> Value {
    json!({
        "repo": b.repo,
        "status": b.status,
        "builtAt": b.built_at,
        "setUp": b.setup.is_some(),
        "failedApps": b.failed_apps.len(),
        "cancelledAt": b.cancelled_at,
    })
}

/// Every account with its sign-ins and bases. `signIns` and `bases` at the
/// top are the named account's, else the one a verb naming none acts on, or
/// with several the first Boat one: what a CLI from before several reads.
async fn status(named: Option<&str>) -> Result<Value, String> {
    let all = names(true).await;
    let chosen = match named {
        Some(n) => {
            let a = account_for(named, None).await?;
            if !all.iter().any(|x| x.account == a) {
                return Err(format!("No sandbox account {n} here. Held: {}.", listing(&all.iter().collect::<Vec<_>>())));
            }
            Some(a)
        }
        None => {
            let held: Vec<Account> = all.iter().map(|n| n.account).collect();
            only(&held, None).ok().or_else(|| held.iter().copied().find(|a| a.provider == Provider::Boat))
        }
    };
    let mut accounts = Vec::new();
    let mut top = (Value::Null, Vec::new());
    for n in &all {
        let id = Some(n.account.id());
        let sign_ins = super::boat_sign_ins(id.clone()).await.ok();
        let bases: Vec<Value> = super::boat_bases(id).await?.iter().map(summary).collect();
        if chosen == Some(n.account) {
            top = (data(&sign_ins), bases.clone());
        }
        accounts.push(json!({
            "id": n.account.id(),
            "provider": n.account.provider.id(),
            "providerName": n.account.provider.label(),
            "name": n.name,
            "label": n.label,
            "account": n.checked,
            "signIns": sign_ins,
            "bases": bases,
        }));
    }
    // Every provider, as the app's Add sandbox lists them: a CLI from before
    // several accounts prints one line each, connected where any account is.
    let providers: Vec<Value> = Provider::all()
        .into_iter()
        .map(|p| {
            let on: Vec<&Named> = all.iter().filter(|n| n.account.provider == p).collect();
            let shown = on.iter().find(|n| Some(n.account) == chosen).or(on.first());
            let account = shown.map(|n| n.checked.clone()).unwrap_or_default();
            json!({ "id": p.id(), "name": p.label(), "account": account })
        })
        .collect();
    Ok(json!({
        "providers": providers,
        "account": chosen.map(Account::id),
        "accounts": accounts,
        "signIns": top.0,
        "bases": top.1,
    }))
}

/// `repo`'s base, or a fresh one with nothing saved: every repo has a base
/// to set up, as every project on the page has a row.
async fn base(repo: &str, id: &Option<String>) -> Result<BoatBase, String> {
    let bases = super::boat_bases(id.clone()).await?;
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
        agents: None,
        dray_tried: None,
        agents_checked_at: None,
        job: None,
        auto: None,
        auto_from: None,
        failed_apps: Vec::new(),
        cancelled_at: None,
        logins_due: false,
        size: None,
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

async fn detect(repo: &str, save: bool, id: &Option<String>) -> Result<Value, String> {
    let (found, from) = detected(repo).await?;
    let current = base(repo, id).await?;
    let saved = current.setup.as_ref();
    // Names the repo's env example lists that the setup has no value for:
    // values are the reader's to give, so detection never saves one.
    let missing: Vec<&String> = found.env.iter().filter(|n| !saved.is_some_and(|s| s.env.contains(n))).collect();
    let mut answer = json!({ "detected": found, "from": from, "envMissing": missing });
    if save {
        let next = merged(saved, &found);
        let env = kept_env(&next);
        answer["base"] = data(&super::boat_base_save_setup(repo.to_string(), save_of(next, env), id.clone()).await?);
    }
    Ok(answer)
}

async fn set(repo: &str, change: SandboxSetupChange, id: &Option<String>) -> Result<Value, String> {
    let current = base(repo, id).await?;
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
    let saved = super::boat_base_save_setup(repo.to_string(), save_of(setup, env), id.clone()).await?;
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

    fn held(provider: Provider, slot: u32, org: Option<&str>) -> (Account, BoatAccount) {
        let checked = BoatAccount { connected: true, login: Some("maya".into()), org: org.map(str::to_string), error: None };
        (Account { provider, slot }, checked)
    }

    /// As the app names them: the provider alone where it has one account,
    /// and a second answering the same name numbered.
    #[test]
    fn accounts_are_named_as_the_app_names_them() {
        let all = names_of(vec![
            held(Provider::Boat, 0, Some("Dray")),
            held(Provider::Boat, 7, Some("Dray")),
            held(Provider::Boat, 9, None),
            held(Provider::E2b, 0, None),
        ]);
        let got: Vec<(&str, &str)> = all.iter().map(|n| (n.name.as_str(), n.label.as_str())).collect();
        assert_eq!(got, [("Dray", "Boat · Dray"), ("Dray 2", "Boat · Dray 2"), ("maya", "Boat · maya"), ("maya", "E2B")]);
        assert_eq!(listing(&all.iter().take(2).collect::<Vec<_>>()), "Boat · Dray (boat) and Boat · Dray 2 (boat-00000007)");
    }

    /// The CLI's help names providers off `dray_proto`, which it compiles
    /// without this crate, so the two lists must stay one.
    #[test]
    fn the_cli_names_every_provider() {
        let ours: Vec<(&str, &str)> = Provider::BUILT_IN.iter().map(|p| (p.id(), p.label())).collect();
        let cli: Vec<(&str, &str)> = dray_proto::SANDBOX_PROVIDERS.iter().map(|p| (p.id, p.name)).collect();
        assert_eq!(ours, cli);
        assert_eq!(provider_of("Instabox").ok(), Some(Provider::Instabox));
        assert_eq!(provider_of(" e2b ").ok(), Some(Provider::E2b));
        assert!(provider_of("daytona").unwrap_err().contains("boat, instabox, agent37, e2b"));
    }

    /// One account is the account, whichever slot it holds; several are
    /// refused unless only one is Boat's and no provider was named.
    #[test]
    fn a_verb_naming_none_takes_the_only_account() {
        let boat = |slot| Account { provider: Provider::Boat, slot };
        let e2b = Account::first(Provider::E2b);
        assert_eq!(only(&[], None), Ok(boat(0)));
        assert_eq!(only(&[boat(5)], None), Ok(boat(5)));
        assert_eq!(only(&[boat(5), e2b], None), Ok(boat(5)));
        assert_eq!(only(&[boat(0), boat(5)], None), Err(vec![boat(0), boat(5)]));
        assert_eq!(only(&[], Some(Provider::E2b)), Ok(e2b));
    }

    /// `--account boat` is what `ls` prints for a lone second-slot account,
    /// so it means that one; an id not held is `connect`'s alone.
    #[test]
    fn an_id_names_only_what_the_server_holds() {
        let boat = |slot| Account { provider: Provider::Boat, slot };
        assert_eq!(by_id(boat(0), &[boat(11)], false), Some(boat(11)));
        assert_eq!(by_id(boat(0), &[boat(11)], true), Some(boat(11)));
        assert_eq!(by_id(boat(0), &[], false), Some(boat(0)));
        assert_eq!(by_id(boat(0), &[boat(11), boat(12)], true), None);
        assert_eq!(by_id(boat(12), &[boat(0), boat(12)], false), Some(boat(12)));
        assert_eq!(by_id(boat(13), &[boat(12)], false), None);
        assert_eq!(by_id(boat(13), &[boat(12)], true), Some(boat(13)));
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

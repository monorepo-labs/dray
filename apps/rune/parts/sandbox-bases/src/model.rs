//! What this page alone works out, with nothing drawn. The rest is `ui-cloud`'s.

use std::collections::BTreeSet;

use ui_base::cloud::{self, CloudApp, CloudProjectConfig, DetectedSetup, ProjectSave};
use ui_base::cloud::{compare_versions, github_slug};
use ui_base::dray_core::byo_boat::{AutoRebuild, BaseApp, BaseSetup, BoatBase, Every, SignIns};

/// Whether a server says it runs a release older than `since`. One that has said none never is.
pub fn older_than(release: Option<&str>, since: &str) -> bool {
    release.is_some_and(|have| compare_versions(have, since).is_lt())
}

/// Whether tasks can start from it: a saved snapshot, or a stopped sandbox kept in its place.
pub fn has_base(base: &BoatBase) -> bool {
    let full = |s: &Option<String>| s.as_deref().is_some_and(|s| !s.is_empty());
    full(&base.snapshot) || full(&base.kept)
}

/// What a base still waits on, or `None` once GitHub and an agent are signed in.
pub fn bases_need(signed: Option<&SignIns>) -> Option<&'static str> {
    let agent = signed.is_some_and(|s| {
        let own = [
            &s.claude,
            &s.codex,
            &s.grok,
            &s.fx,
            &s.pi,
            &s.omp,
            &s.opencode,
            &s.antigravity,
        ];
        own.iter().any(|a| a.is_some()) || !s.acp.is_empty()
    });
    match (signed.is_some_and(|s| s.github.is_some()), agent) {
        (true, true) => None,
        (false, false) => Some("Sign in to GitHub and an agent to set up a base."),
        (true, false) => Some("Sign in to an agent to set up a base."),
        (false, true) => Some("Sign in to GitHub to set up a base."),
    }
}

pub fn repo_name(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo)
}

pub fn same_repo(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Every repo a base could be of, by name. GitHub's own casing is kept: a base
/// clones to `~/dray/<name>`, where a task looks for it under that spelling.
pub fn repos<'a>(projects: impl Iterator<Item = Option<&'a str>>, bases: &'a [BoatBase]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for slug in projects
        .filter_map(github_slug)
        .chain(bases.iter().map(|b| b.repo.as_str()))
    {
        if !out.iter().any(|r| same_repo(r, slug)) {
            out.push(slug.into());
        }
    }
    out.sort_by_key(|r| repo_name(r).to_lowercase());
    out
}

/// A new schedule starts at 03:00 on a Monday, the quiet end of the week.
pub const AUTO_START: AutoRebuild = AutoRebuild {
    every: Every::Daily,
    day: 0,
    minute: 3 * 60,
};

/// The setup page's starting point: what a base saved, with what its checkout
/// says in the gaps. Beside it, which fields the checkout filled.
pub fn with_detected(saved: Option<&BaseSetup>, found: Option<&DetectedSetup>) -> (ProjectSave, BTreeSet<String>) {
    let saved = saved.cloned().map(|s| CloudProjectConfig {
        branch: s.branch,
        runtime: s.runtime,
        install: s.install,
        workspace: s.workspace,
        apps: s.apps.into_iter().map(app_of).collect(),
        env: s.env,
        ..CloudProjectConfig::default()
    });
    cloud::with_detected(saved.as_ref(), found)
}

fn app_of(app: BaseApp) -> CloudApp {
    CloudApp {
        name: app.name,
        path: app.path,
        enabled: app.enabled,
        build: app.build,
        test: app.test,
    }
}

/// Fix on a base's failed app (`lib/baseFix.ts`): what the task it starts is told.
pub struct BaseFix<'a> {
    pub repo: &'a str,
    pub app: (&'a str, &'a str, &'a str),
    pub error: &'a str,
    /// The server kept the build's whole output, which `dray sandbox base log` prints.
    pub log: bool,
    /// The machine holding the base, `None` for the one the task runs on.
    pub machine: Option<&'a str>,
}

/// The task's brief: the app, its build and the error, and how to mend the base
/// with `dray sandbox` rather than leave a note for the reader.
pub fn base_fix_prompt(fix: &BaseFix) -> String {
    let sandbox = match fix.machine {
        Some(machine) => format!("dray sandbox --machine {}", serde_json::Value::from(machine)),
        None => "dray sandbox".into(),
    };
    let (name, path, build) = fix.app;
    let repo = fix.repo;
    let place = if path == "." { "the repo's root" } else { path };
    let error = fix.error.trim();
    let log = if fix.log {
        format!(
            "Those are the lines naming the error. The build's whole output: `{sandbox} base log {repo} --app {path}`\n\n"
        )
    } else {
        String::new()
    };
    format!(
        "{name} ({place}) failed to build in the Boat sandbox base for {repo}.\n\n\
         Its build command: `{build}`\n\n\
         The error from the base build:\n```\n{error}\n```\n\n{log}\
         Work out what the base is missing, a system package, a setup step or a wrong command, and fix the base's setup with `{sandbox} base set {repo} …`; `{sandbox} base show {repo}` shows it. A system package goes in --install, before the project's own install. Then rebuild with `{sandbox} base build {repo} --no-wait` and follow it with `{sandbox} base wait {repo} --max-minutes 1` until it ends, again until {name} builds. Change the project's own code only where the build itself is broken, and say so."
    )
}

#[cfg(test)]
mod tests;

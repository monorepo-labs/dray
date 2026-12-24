use serde_json::json;
use ui_base::cloud::{EnvEdit, since};

use super::*;

fn env(rows: &[(&str, Option<&str>)]) -> Vec<EnvEdit> {
    rows.iter()
        .map(|(name, value)| EnvEdit {
            name: name.to_string(),
            value: value.map(str::to_string),
            ..EnvEdit::default()
        })
        .collect()
}

fn app(name: &str, path: &str, enabled: bool, build: &str, test: &str) -> BaseApp {
    BaseApp {
        name: name.into(),
        path: path.into(),
        enabled,
        build: build.into(),
        test: test.into(),
    }
}

fn found(v: serde_json::Value) -> DetectedSetup {
    serde_json::from_value(v).unwrap()
}

// serverUpdate.test.ts, olderThan
#[test]
fn a_server_that_says_no_release_is_never_old() {
    assert!(older_than(Some("0.26.0"), since::BOAT_UPKEEP));
    assert!(!older_than(Some("0.27.0"), since::BOAT_UPKEEP));
    assert!(older_than(Some("0.35.3"), since::AGENT_UPKEEP));
    assert!(!older_than(Some("0.28.0-beta.1"), since::BOAT_UPKEEP));
    assert!(older_than(Some("0.27.0-beta.2"), since::BOAT_UPKEEP));
    assert!(!older_than(None, since::AGENT_UPKEEP));
}

// cloudAccount.test.ts, withDetected
#[test]
fn detection_fills_what_nothing_saved_and_marks_it() {
    let saved = BaseSetup {
        branch: "main".into(),
        runtime: "Node 20".into(),
        apps: vec![app("web", "apps/web", false, "mine", "")],
        env: vec!["A".into()],
        ..BaseSetup::default()
    };
    let (setup, marks) = with_detected(
        Some(&saved),
        Some(&found(json!({
            "runtime": "Node 22.19 · pnpm 10.4",
            "install": "pnpm install --frozen-lockfile",
            "workspace": "pnpm workspace",
            "apps": [
                { "name": "web", "path": "apps/web", "build": "pnpm --filter web build", "test": "pnpm --filter web test" },
                { "name": "api", "path": "apps/api", "build": "pnpm --filter api build", "test": null },
            ],
        }))),
    );
    assert_eq!(setup.runtime, "Node 20");
    assert_eq!(setup.install, "pnpm install --frozen-lockfile");
    assert_eq!(
        setup.apps,
        [
            app("web", "apps/web", false, "mine", "pnpm --filter web test"),
            app("api", "apps/api", true, "pnpm --filter api build", ""),
        ]
        .map(app_of)
    );
    assert_eq!(setup.env, env(&[("A", None)]));
    let marks: Vec<_> = marks.into_iter().collect();
    assert_eq!(marks, ["apps/api:build", "apps/web:test", "install"]);
}

#[test]
fn detection_adds_the_env_examples_names_empty() {
    let example = |names| {
        found(
            json!({ "runtime": "Node · pnpm 11.9 · Rust", "install": null, "workspace": null, "apps": [], "env": names }),
        )
    };
    let (setup, _) = with_detected(None, Some(&example(json!(["DATABASE_URL", "API_KEY"]))));
    assert_eq!(setup.env, env(&[("DATABASE_URL", Some("")), ("API_KEY", Some(""))]));

    let saved = BaseSetup {
        branch: "main".into(),
        env: vec!["API_KEY".into()],
        ..BaseSetup::default()
    };
    let (setup, _) = with_detected(Some(&saved), Some(&example(json!(["DATABASE_URL", "API_KEY"]))));
    assert_eq!(setup.env, env(&[("API_KEY", None), ("DATABASE_URL", Some(""))]));
}

// baseFix.test.ts
fn fix() -> BaseFix<'static> {
    BaseFix {
        repo: "acme/app",
        app: (
            "core",
            "crates/core",
            "cargo build --manifest-path crates/core/Cargo.toml",
        ),
        error: "  error: linking with `cc` failed\n",
        log: false,
        machine: None,
    }
}

#[test]
fn a_fix_carries_the_app_its_build_the_error_and_the_commands() {
    let prompt = base_fix_prompt(&fix());
    for want in [
        "core (crates/core) failed to build in the Boat sandbox base for acme/app.",
        "`cargo build --manifest-path crates/core/Cargo.toml`",
        "```\nerror: linking with `cc` failed\n```",
        "`dray sandbox base set acme/app …`",
        "`dray sandbox base build acme/app --no-wait`",
    ] {
        assert!(prompt.contains(want), "{want}");
    }
    assert!(!prompt.contains("base log"));
}

#[test]
fn a_fix_names_the_full_log_where_one_was_kept() {
    let prompt = base_fix_prompt(&BaseFix { log: true, ..fix() });
    assert!(prompt.contains("`dray sandbox base log acme/app --app crates/core`"));
}

#[test]
fn a_fix_points_every_command_at_the_machine_holding_the_base() {
    let prompt = base_fix_prompt(&BaseFix {
        machine: Some("build box"),
        ..fix()
    });
    assert!(prompt.contains("`dray sandbox --machine \"build box\" base set acme/app …`"));
    assert!(!prompt.contains("`dray sandbox base"));
}

#[test]
fn a_base_waits_on_github_and_one_agent() {
    let signed = |v| serde_json::from_value::<SignIns>(v).unwrap();
    let who = json!({ "who": "ada", "at": "2026-01-01T00:00:00Z" });
    let both = "Sign in to GitHub and an agent to set up a base.";
    assert_eq!(bases_need(None), Some(both));
    assert_eq!(bases_need(Some(&signed(json!({})))), Some(both));
    assert_eq!(
        bases_need(Some(&signed(json!({ "github": who })))),
        Some("Sign in to an agent to set up a base.")
    );
    assert_eq!(
        bases_need(Some(&signed(json!({ "codex": who })))),
        Some("Sign in to GitHub to set up a base.")
    );
    assert_eq!(bases_need(Some(&signed(json!({ "github": who, "pi": who })))), None);
    assert_eq!(
        bases_need(Some(&signed(json!({ "github": who, "acp": { "goose": who } })))),
        None
    );
}

#[test]
fn repos_are_every_project_and_base_once_by_name() {
    let base: BoatBase = serde_json::from_value(json!({ "repo": "acme/Web", "status": "ready" })).unwrap();
    let remotes = [
        Some("github.com/acme/zebra"),
        Some("github.com/ACME/web"),
        Some("gitlab.com/x/y"),
        None,
    ];
    assert_eq!(repos(remotes.into_iter(), &[base]), ["ACME/web", "acme/zebra"]);
}

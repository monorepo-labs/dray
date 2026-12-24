use std::cmp::Ordering;

use chrono::FixedOffset;
use serde_json::json;

use super::*;

fn base(agents: serde_json::Value) -> BoatBase {
    serde_json::from_value(json!({ "repo": "acme/web", "status": "ready", "agents": agents })).unwrap()
}

fn home(more: serde_json::Value) -> Home {
    let mut v = json!({ "dray": null, "exists": true, "updating": false, "error": null });
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(v).unwrap()
}

fn env(rows: &[(&str, Option<&str>)]) -> Vec<EnvEdit> {
    rows.iter()
        .map(|(name, value)| EnvEdit {
            name: name.to_string(),
            value: value.map(str::to_string),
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

fn found(v: serde_json::Value) -> Detected {
    serde_json::from_value(v).unwrap()
}

// changelog.test.ts, compareVersions
#[test]
fn versions_order_by_number_prerelease_below_its_release() {
    assert_eq!(compare_versions("0.27.0", "0.26.9"), Ordering::Greater);
    assert_eq!(compare_versions("0.10.0", "0.9.0"), Ordering::Greater);
    assert_eq!(compare_versions("0.27.0-beta.1", "0.27.0"), Ordering::Less);
    assert_eq!(compare_versions("0.27.0-beta.10", "0.27.0-beta.2"), Ordering::Greater);
    assert_eq!(compare_versions("0.27.0", "0.27.0"), Ordering::Equal);
}

// serverUpdate.test.ts, olderThan
#[test]
fn a_server_that_says_no_release_is_never_old() {
    assert!(older_than(Some("0.26.0"), BOAT_UPKEEP));
    assert!(!older_than(Some("0.27.0"), BOAT_UPKEEP));
    assert!(older_than(Some("0.35.3"), AGENT_UPKEEP));
    assert!(!older_than(Some("0.28.0-beta.1"), BOAT_UPKEEP));
    assert!(older_than(Some("0.27.0-beta.2"), BOAT_UPKEEP));
    assert!(!older_than(None, AGENT_UPKEEP));
}

// byoBoat.test.ts, agentsBehind
#[test]
fn agents_behind_follows_the_servers_last_check() {
    let on = |behind: &[&str]| base(json!({ "on": { "codex": "0.170.0" }, "behind": behind }));
    assert!(agents_behind(&on(&["codex"])));
    assert!(!agents_behind(&on(&[])));
    assert!(!agents_behind(&base(serde_json::Value::Null)));
}

// byoBoat.test.ts, offersHomeAgents
#[test]
fn home_agents_are_offered_where_one_was_never_read() {
    assert!(offers_home_agents(Some(&home(json!({ "agents": null })))));
    assert!(offers_home_agents(Some(&home(
        json!({ "agents": { "on": {}, "behind": ["codex"] } })
    ))));
    assert!(!offers_home_agents(Some(&home(
        json!({ "agents": { "on": { "codex": "0.179.0" }, "behind": [] } })
    ))));
}

#[test]
fn home_agents_are_not_offered_where_there_is_none_one_updates_or_the_server_is_older() {
    assert!(!offers_home_agents(Some(&home(
        json!({ "exists": false, "agents": null })
    ))));
    assert!(!offers_home_agents(Some(&home(
        json!({ "updating": true, "agents": null })
    ))));
    assert!(!offers_home_agents(Some(&home(json!({})))));
    assert!(!offers_home_agents(None));
}

// byoBoat.test.ts, drayBehind
#[test]
fn dray_is_behind_only_below_the_newest_release() {
    assert!(dray_behind(Some("0.26.0"), Some("0.27.0")));
    assert!(!dray_behind(Some("0.27.0"), Some("0.27.0")));
    assert!(!dray_behind(Some("0.28.0-beta.1"), Some("0.27.0")));
    assert!(dray_behind(None, Some("0.27.0")), "one that never said");
    assert!(!dray_behind(Some("0.1.0"), None), "releases unread");
}

// byoBoat.test.ts, auto rebuild schedule
#[test]
fn a_kathmandu_monday_is_sunday_in_utc_and_reads_back() {
    let zone = FixedOffset::east_opt(5 * 3600 + 45 * 60).unwrap();
    // A Wednesday.
    let now = "2026-12-09T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let local = AutoRebuild {
        every: Every::Weekly,
        day: 0,
        minute: 3 * 60,
    };
    let utc = auto_to_utc(local, now.with_timezone(&zone));
    assert_eq!(
        utc,
        AutoRebuild {
            every: Every::Weekly,
            day: 6,
            minute: 21 * 60 + 15
        }
    );
    assert_eq!(auto_to_local(utc, now, &zone), local);
}

#[test]
fn a_daily_time_keeps_across_zones() {
    let zone = FixedOffset::west_opt(8 * 3600).unwrap();
    let now = "2026-12-09T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let local = AutoRebuild {
        every: Every::Daily,
        day: 0,
        minute: 22 * 60,
    };
    let back = auto_to_local(auto_to_utc(local, now.with_timezone(&zone)), now, &zone);
    assert_eq!(back.minute, 22 * 60);
}

#[test]
fn a_schedule_reads_as_a_row_says_it() {
    let auto = |every, day, minute| auto_label(AutoRebuild { every, day, minute });
    assert_eq!(auto(Every::Daily, 2, 3 * 60), "Daily 03:00");
    assert_eq!(auto(Every::Weekly, 0, 21 * 60 + 15), "Mon 21:15");
}

// byoBoat.test.ts, sandbox accounts
#[test]
fn an_accounts_id_names_its_provider() {
    assert_eq!(provider_of("boat"), "boat");
    assert_eq!(provider_of("agent37-0000beef"), "agent37");
    assert_eq!(provider_of("cubicle-0000beef"), "cubicle");
    assert_eq!(provider_label("e2b"), Some("E2B"));
    assert_eq!(provider_label("cubicle"), None);
}

// cloud.test.ts, githubSlug
#[test]
fn a_slug_is_a_github_remotes_alone() {
    assert_eq!(github_slug(Some("github.com/octocat/app")), Some("octocat/app"));
    assert_eq!(github_slug(Some("gitlab.com/octocat/app")), None);
    assert_eq!(github_slug(None), None);
    assert_eq!(github_slug(Some("ssh.github.com/octocat/app")), Some("octocat/app"));
    assert_eq!(github_slug(Some("www.github.com/octocat/app")), Some("octocat/app"));
    assert_eq!(github_slug(Some("notgithub.com/octocat/app")), None);
}

// cloudAccount.test.ts, parseDotenv
#[test]
fn a_dotenv_reads_keys_quotes_exports_and_comments() {
    let text =
        "# db\nDATABASE_URL=\"postgres://a b\"\nexport KEY='v=1'\nPLAIN=x # note\nBAD LINE\n=nothing\nKEY=later\n";
    assert_eq!(
        parse_dotenv(text),
        env(&[
            ("DATABASE_URL", Some("postgres://a b")),
            ("KEY", Some("later")),
            ("PLAIN", Some("x"))
        ])
    );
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
    );
    assert_eq!(setup.env, env(&[("A", None)]));
    let mut marks: Vec<_> = marks.into_iter().collect();
    marks.sort();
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

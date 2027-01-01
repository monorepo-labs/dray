//! `./snap secrets`
//!
//! The same made-up asks as the React demo pages `demo/secrets.html` and
//! `demo/signin-card.html`, so the two can be laid side by side.

use std::sync::Arc;

use part_secrets::State;
use part_secrets::state::{Answer, Choice, Sharing, SignAnswer, VaultRow};
use rune::{Side, col, el};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::kit::At;
use ui_base::store::{Load, fixture::event_json};
use ui_base::{App, Place, Value, fixture, json, snapshot};
use ui_vault::LOCAL;
use ui_vault::fixture::{machine, status, vault_is};

/// A chat whose machine is this one, and a bot's whose tasks run elsewhere.
const TASK: &str = "idle";
const BOT: &str = "bot-chat";
const LONG: &str = "AN_ENTERPRISE_IDENTITY_PROVIDER_SERVICE_ACCOUNT_CREDENTIAL_FOR_THE_STAGING_CLUSTER";
const SAVED: [&str; 3] = ["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY"];

fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

/// The world, with `payloads` as the events of `session`.
fn chat(app: &mut App, session: &'static str, height: f32, payloads: Vec<Value>) {
    app.use_parts(&[&ui_vault::Vaults, &part_secrets::Secrets]);
    fixture::world(app);
    machine(app, "remotebox", "remotebox", "a-chat-there");
    machine(app, "boat-dray", "boat-dray", "a-chat-on-boat");
    let servers = json!([
        { "id": "remotebox", "name": "remotebox", "status": "connected", "kind": "linux" },
        { "id": "boat-dray", "name": "boat-dray", "status": "connected", "kind": "boat" },
    ]);
    app.cloud
        .set_servers(serde_json::from_value(servers).expect("the servers"));
    let kept: &[&str] = &["CLOUDFLARE_API_TOKEN", "DATABASE_URL", "RESEND_API_KEY"];
    holds(app, &[("remotebox", kept)]);
    vault_is(app, LOCAL, Keeper::Keychain, VaultState::Open);
    vault(app, "remotebox", VaultState::Locked);
    vault(app, "boat-dray", VaultState::NoPassphrase);
    app.store.open(session).load = Load::Ready;
    for (i, payload) in payloads.into_iter().enumerate() {
        app.store.event(
            "agent_event",
            &event_json(session, &format!("s{i}"), i as u64 + 50, payload),
        );
    }
    app.stage((560.0, height), |app| {
        let mut chats: Vec<_> = app.store.chats.iter().collect();
        chats.sort_by_key(|(id, _)| *id);
        let rows = chats.into_iter().flat_map(|(id, chat)| {
            chat.events.iter().filter_map(move |e| match &e.payload {
                P::SecretRequested { bot: false, .. } | P::VaultUnlockRequested { .. } => app.draw(Place::Ask(e)),
                _ => app.draw(Place::Row(id, e)),
            })
        });
        let page = col().w(560.0).gap(16.0).padding(24.0).children(rows);
        el().w_full().h_full().fill(app.look().c.background).child(page)
    });
}

/// What each machine has saved, by its id. One left out has nothing.
fn holds(app: &mut App, kept: &[(&'static str, &[&str])]) {
    let kept: Vec<(&str, Value)> = kept
        .iter()
        .map(|(server, names)| (*server, names.iter().map(|n| json!({ "name": n })).collect()))
        .collect();
    let says = Arc::new(move |server: &str, cmd: &str| {
        Ok(match cmd {
            "list_secrets" => kept
                .iter()
                .find(|(s, _)| *s == server)
                .map_or(json!([]), |(_, n)| n.clone()),
            _ => status(Keeper::Passphrase, VaultState::Open),
        })
    });
    let there = says.clone();
    app.answer_with(&["vault_status", "list_secrets"], move |cmd, _| says(LOCAL, cmd));
    app.answer_elsewhere(move |server, cmd, _| there(server, cmd));
}

/// How `server`'s passphrase vault stands. Hearing it reads its names again.
fn vault(app: &mut App, server: &str, state: VaultState) {
    vault_is(app, server, Keeper::Passphrase, state);
}

fn alone(app: &mut App) {
    app.machines.servers.list.clear();
}

fn ask(name: &str, more: Value) -> Value {
    let mut ask = json!({
        "type": "secret_requested", "requestId": "q", "name": name,
        "reason": "Sign gh in", "url": "https://github.com/settings/tokens",
    });
    extend(&mut ask, more);
    ask
}

fn extend(to: &mut Value, more: Value) {
    if let (Some(to), Value::Object(more)) = (to.as_object_mut(), more) {
        to.extend(more);
    }
}

fn saved() -> Value {
    ask(
        "GITHUB_TOKEN",
        json!({ "savedNames": SAVED, "closest": "GITHUB_TOKEN" }),
    )
}

fn remote(more: Value) -> Value {
    let mut task = json!({
        "sessionId": "01a21700-demo-remote-task", "title": "Deploy the worker",
        "machine": "remotebox", "machineId": "remotebox", "requestId": "r1", "keeps": true,
    });
    extend(&mut task, more);
    task
}

fn group(names: &[&str], more: Value) -> Vec<Value> {
    let one = |name: &&str| {
        let mut one = json!({
            "type": "secret_requested", "requestId": format!("g-{name}"), "name": name,
            "label": "Cloudflare R2", "reason": "Upload release builds", "group": "g",
            "url": "https://dash.cloudflare.com/profile/api-tokens",
        });
        if *name == "R2_BUCKET" {
            extend(
                &mut one,
                json!({ "savedNames": ["R2_BUCKET", "NPM_TOKEN"], "closest": "R2_BUCKET" }),
            );
        }
        extend(&mut one, more.clone());
        one
    };
    names.iter().map(one).collect()
}

const R2: [&str; 4] = ["R2_ACCOUNT_ID", "R2_ACCESS_KEY_ID", "R2_SECRET_ACCESS_KEY", "R2_BUCKET"];

fn sign_in(service: &str, url: &str, reason: &str, more: Value, task: Option<Value>) -> Value {
    let mut shown = json!({ "service": service });
    extend(&mut shown, more);
    let mut ask = json!({
        "type": "secret_requested", "requestId": "s", "name": "SIGN_IN",
        "reason": reason, "url": url, "signIn": shown,
    });
    if let Some(task) = task {
        ask["task"] = task;
    }
    ask
}

fn flaky() -> Value {
    remote(json!({
        "sessionId": "01a21700-demo-flaky-task",
        "title": "Fix the flaky worktree test", "machine": "boat-dray", "machineId": "boat-dray",
    }))
}

fn github(task: Option<Value>) -> Value {
    sign_in(
        "GitHub",
        "https://github.com/login/device",
        "So gh can push the branch and open the PR.",
        json!({ "code": "2F14-494A" }),
        task,
    )
}

fn claude() -> Value {
    sign_in(
        "Claude",
        "https://claude.ai/oauth/authorize?x=1",
        "So Claude Code can run on boat-dray.",
        json!({ "paste": true }),
        None,
    )
}

fn answered(name: &str, outcome: &str, more: Value) -> Value {
    let mut line = json!({ "type": "secret_answered", "requestId": "a", "name": name, "outcome": outcome });
    extend(&mut line, more);
    line
}

fn open(app: &mut App, id: &str, trigger: &str) {
    app.open_menu(id, At::Key(trigger.into(), Side::Bottom));
}

fn typed(app: &mut App, id: &str, text: &str) {
    state(app).single(id).value.replace_text(text);
}

/// Asked for under a name nothing is saved as.
fn gh_token(names: &[&str], closest: &str) -> Value {
    ask("GH_TOKEN", json!({ "savedNames": names, "closest": closest }))
}

/// Too many wrong passphrases on this machine.
fn waits(app: &mut App) {
    ui_vault::note_wait(app, LOCAL, "Too many tries. Try again in 2 min.");
}

fn locked_saved(app: &mut App, height: f32) {
    chat(app, TASK, height, vec![saved()]);
    alone(app);
    vault(app, LOCAL, VaultState::Locked);
}

fn elsewhere(app: &mut App, name: &str) {
    chat(
        app,
        TASK,
        230.0,
        vec![ask(name, json!({ "reason": "Deploy the worker" }))],
    );
    vault(app, "remotebox", VaultState::Open);
}

fn main() {
    snapshot::run(&[
        ("secret-paste", |app| {
            chat(app, TASK, 270.0, vec![ask("GITHUB_TOKEN", json!({}))]);
        }),
        ("secret-paste-alone", |app| {
            chat(app, TASK, 270.0, vec![ask("GITHUB_TOKEN", json!({ "url": null }))]);
            alone(app);
        }),
        ("secret-paste-focused", |app| {
            chat(app, TASK, 270.0, vec![ask("GITHUB_TOKEN", json!({}))]);
            app.nav.session = Some(TASK.into());
        }),
        ("secret-typed", |app| {
            chat(app, TASK, 270.0, vec![ask("GITHUB_TOKEN", json!({}))]);
            typed(app, "q", "ghp_example_value");
            state(app).single("q").auto = true;
        }),
        ("secret-sending", |app| {
            chat(app, TASK, 270.0, vec![ask("GITHUB_TOKEN", json!({}))]);
            typed(app, "q", "ghp_example_value");
            state(app).single("q").sending = Some(Answer::Paste);
        }),
        ("secret-error", |app| {
            chat(app, TASK, 300.0, vec![ask("GITHUB_TOKEN", json!({}))]);
            typed(app, "q", "ghp_example_value");
            let c = state(app).single("q");
            c.keep = false;
            c.error = Some("could not write the secret: No space left on device (os error 28)".into());
        }),
        ("secret-saved", |app| chat(app, TASK, 240.0, vec![saved()])),
        ("secret-saved-one", |app| {
            let one = ask(
                "GH_TOKEN",
                json!({ "savedNames": ["GITHUB_TOKEN"], "closest": "GITHUB_TOKEN" }),
            );
            chat(app, TASK, 240.0, vec![one]);
            alone(app);
        }),
        ("secret-use-saved", |app| {
            chat(app, TASK, 480.0, vec![saved()]);
            open(app, "secret/q/vault", "secret/q/another");
        }),
        ("secret-menu-in-field", |app| {
            chat(
                app,
                TASK,
                480.0,
                vec![ask("CLOUDFLARE_TOKEN", json!({ "savedNames": SAVED }))],
            );
            open(app, "secret/q/vault", "secret/q/saved");
        }),
        ("secret-menu-search", |app| {
            chat(app, TASK, 480.0, vec![saved()]);
            open(app, "secret/q/vault", "secret/q/another");
            state(app).query.replace_text("api");
        }),
        ("secret-menu-none", |app| {
            chat(app, TASK, 480.0, vec![saved()]);
            open(app, "secret/q/vault", "secret/q/another");
            state(app).query.replace_text("stripe");
        }),
        ("secret-menu-long", |app| {
            let names: Vec<String> = (0..60).map(|i| format!("SERVICE_{i:02}_API_KEY")).collect();
            chat(
                app,
                TASK,
                620.0,
                vec![ask("SERVICE_12_KEY", json!({ "savedNames": names }))],
            );
            open(app, "secret/q/vault", "secret/q/saved");
        }),
        ("secret-paste-back", |app| {
            chat(app, TASK, 270.0, vec![saved()]);
            let c = state(app).single("q");
            c.chosen = Some(Choice::Paste);
            c.back = Some(VaultRow::here("GITHUB_TOKEN"));
        }),
        ("secret-elsewhere", |app| elsewhere(app, "CLOUDFLARE_API_TOKEN")),
        ("secret-elsewhere-named", |app| {
            elsewhere(app, "CF_TOKEN");
            state(app).single("q").chosen = Some(Choice::Row(VaultRow {
                name: "CLOUDFLARE_API_TOKEN".into(),
                server: Some("remotebox".into()),
                locked: false,
            }));
        }),
        ("secret-locked", |app| locked_saved(app, 230.0)),
        ("secret-locked-wrong", |app| {
            locked_saved(app, 230.0);
            let c = state(app).single("q");
            c.unlock.replace_str("not it");
            c.wrong = true;
        }),
        ("secret-locked-named", |app| {
            chat(app, TASK, 280.0, vec![gh_token(&SAVED[..1], SAVED[0])]);
            alone(app);
            vault(app, LOCAL, VaultState::Locked);
        }),
        ("secret-locked-pick", |app| {
            chat(app, TASK, 280.0, vec![gh_token(&SAVED, SAVED[0])]);
            vault(app, LOCAL, VaultState::Locked);
        }),
        ("secret-locked-menu", |app| {
            chat(app, TASK, 480.0, vec![gh_token(&SAVED, SAVED[0])]);
            vault(app, LOCAL, VaultState::Locked);
            open(app, "secret/q/vault", "secret/q/pick");
        }),
        ("secret-locked-long", |app| {
            chat(app, TASK, 340.0, vec![gh_token(&[LONG, "NPM_TOKEN"], LONG)]);
            alone(app);
            vault(app, LOCAL, VaultState::Locked);
        }),
        ("secret-locked-wait", |app| {
            locked_saved(app, 260.0);
            waits(app);
            state(app).single("q").unlock.replace_str("not it");
        }),
        ("secret-save-wait", |app| {
            chat(app, TASK, 340.0, vec![ask("GITHUB_TOKEN", json!({}))]);
            alone(app);
            vault(app, LOCAL, VaultState::Locked);
            waits(app);
            typed(app, "q", "ghp_example_value");
            state(app).single("q").unlock.replace_str("not it");
        }),
        ("secret-group-wait", |app| {
            chat(app, TASK, 560.0, group(&R2, json!({})));
            vault(app, LOCAL, VaultState::Locked);
            waits(app);
        }),
        ("secret-group-long", |app| {
            let long = "STRIPE_RESTRICTED_LIVE_KEY_FOR_BILLING_PROD";
            let more = json!({ "savedNames": [long, "NPM_TOKEN"], "closest": long });
            chat(app, TASK, 390.0, group(&["STRIPE_KEY", "GH_TOKEN"], more));
        }),
        ("secret-reset", |app| {
            locked_saved(app, 230.0);
            state(app).single("q").resetting = true;
        }),
        ("secret-new-passphrase", |app| {
            chat(app, TASK, 320.0, vec![ask("GITHUB_TOKEN", json!({}))]);
            alone(app);
            vault(app, LOCAL, VaultState::NoPassphrase);
            let pass = &mut state(app).single("q").new_pass;
            pass.passphrase.replace_str("correct horse");
            pass.repeat.replace_str("correct hor");
        }),
        ("secret-save-locked", |app| {
            chat(app, TASK, 320.0, vec![ask("GITHUB_TOKEN", json!({}))]);
            alone(app);
            vault(app, LOCAL, VaultState::Locked);
        }),
        ("secret-bot", |app| {
            chat(
                app,
                BOT,
                300.0,
                vec![ask("CLOUDFLARE_API_TOKEN", json!({ "task": remote(json!({})) }))],
            );
        }),
        ("secret-bot-machines", |app| {
            chat(
                app,
                BOT,
                300.0,
                vec![ask("CLOUDFLARE_API_TOKEN", json!({ "task": remote(json!({})) }))],
            );
            app.store.land_sessions(json!([ui_base::store::fixture::session_json(
                "01a21700-demo-remote-task",
                "Deploy the worker",
                "2026-01-01T11:00:00Z",
                json!({ "cwd": "/home/ada/.dray/bots/developer" }),
            )]));
            open(app, "secret/q/machine", "secret/q/machine");
        }),
        ("secret-saved-there", |app| {
            let there = json!({
                "savedNames": ["NPM_TOKEN"], "closest": "NPM_TOKEN", "url": null,
                "reason": "Publish the package", "task": remote(json!({ "savedThere": true })),
            });
            chat(app, BOT, 260.0, vec![ask("NPM_TOKEN", there)]);
            alone(app);
        }),
        ("secret-long", |app| {
            let name = LONG;
            let long = json!({
                "savedNames": [name, "NPM_TOKEN"], "closest": name,
                "reason": "Sign the release build in to the identity provider so that the notarisation step can fetch its certificate",
                "url": "https://console.example.com/organisations/dray/projects/staging/service-accounts/credentials/new",
                "task": remote(json!({ "title": "Rotate every credential the staging cluster uses before the audit starts on Monday" })),
            });
            chat(app, BOT, 330.0, vec![ask(name, long)]);
        }),
        ("secret-group", |app| {
            chat(app, TASK, 540.0, group(&R2, json!({})));
        }),
        ("secret-group-3", |app| {
            chat(app, TASK, 460.0, group(&[R2[0], R2[1], R2[3]], json!({})));
            let g = state(app).group("g-R2_ACCOUNT_ID");
            for name in [R2[0], R2[1]] {
                let one: ui_base::dray_core::events::AgentEvent =
                    serde_json::from_value(event_json(TASK, "x", 1, group(&[name], json!({})).remove(0)))
                        .expect("an ask");
                let ask = part_secrets::ask::Ask::of(&one).expect("an ask");
                let f = g.field(&ask);
                if name == R2[0] {
                    f.value.replace_text("0123456789abcdef");
                    f.filled = true;
                    f.keep = true;
                } else {
                    f.declined = true;
                }
            }
        }),
        ("secret-group-sending", |app| {
            chat(app, TASK, 540.0, group(&R2, json!({})));
            state(app).group("g-R2_ACCOUNT_ID").sending = Some(Sharing::Share);
        }),
        ("secret-group-elsewhere", |app| {
            chat(app, TASK, 460.0, group(&R2[..3], json!({})));
            holds(app, &[("remotebox", &R2[..2]), ("boat-dray", &R2[1..2])]);
            vault(app, "remotebox", VaultState::Open);
            vault(app, "boat-dray", VaultState::Locked);
        }),
        ("secret-group-locked", |app| {
            chat(app, TASK, 540.0, group(&R2, json!({})));
            vault(app, LOCAL, VaultState::Locked);
            let g = state(app).group("g-R2_ACCOUNT_ID");
            g.unlock.replace_str("nope");
            g.wrong = true;
        }),
        ("secret-group-bot", |app| {
            chat(app, BOT, 480.0, group(&R2[..3], json!({ "task": remote(json!({})) })));
        }),
        ("secret-picker", |app| {
            chat(app, TASK, 600.0, group(&R2, json!({})));
            state(app).group("g-R2_ACCOUNT_ID").picking = Some("g-R2_BUCKET".into());
        }),
        ("secret-picker-search", |app| {
            let many = [
                "AWS_ACCESS_KEY_ID",
                "CLOUDFLARE_API_TOKEN",
                "GH_TOKEN",
                "GITHUB_TOKEN",
                "NPM_TOKEN",
                "OPENAI_API_KEY",
                "SENTRY_AUTH_TOKEN",
                "STRIPE_SECRET_KEY",
            ];
            let more = json!({ "savedNames": many, "closest": "GITHUB_TOKEN" });
            chat(app, TASK, 600.0, group(&["GITHUB_TOKEN", "GH_TOKEN"], more));
            state(app).group("g-GITHUB_TOKEN").picking = Some("g-GITHUB_TOKEN".into());
        }),
        ("vault-unlock", |app| {
            let names = ["CLOUDFLARE_API_TOKEN", "NPM_TOKEN"];
            let unlock = json!({ "type": "vault_unlock_requested", "requestId": "u", "names": names });
            chat(app, TASK, 200.0, vec![unlock]);
            vault(app, LOCAL, VaultState::Locked);
        }),
        ("signin-code", |app| chat(app, TASK, 240.0, vec![github(None)])),
        ("signin-bot", |app| chat(app, BOT, 270.0, vec![github(Some(flaky()))])),
        ("signin-copied", |app| {
            chat(app, TASK, 240.0, vec![github(None)]);
            state(app).sign_in("s").copied = Some(1);
        }),
        ("signin-opening", |app| {
            chat(app, TASK, 240.0, vec![github(None)]);
            let c = state(app).sign_in("s");
            (c.copied, c.said) = (Some(1), Some(1));
        }),
        ("signin-link", |app| {
            let vercel = sign_in(
                "Vercel",
                "https://www.vercel.com/device",
                "So vercel can deploy apps/docs.",
                json!({}),
                None,
            );
            chat(app, TASK, 180.0, vec![vercel]);
        }),
        ("signin-paste", |app| chat(app, TASK, 230.0, vec![claude()])),
        ("signin-paste-error", |app| {
            chat(app, TASK, 260.0, vec![claude()]);
            let c = state(app).sign_in("s");
            c.code.replace_text("abc#def");
            c.error = Some("the code was not accepted".into());
        }),
        ("signin-paste-sending", |app| {
            chat(app, TASK, 230.0, vec![claude()]);
            let c = state(app).sign_in("s");
            c.code.replace_text("abc#def");
            c.sending = Some(SignAnswer::Send);
        }),
        ("signin-sending", |app| {
            chat(app, TASK, 240.0, vec![github(None)]);
            state(app).sign_in("s").sending = Some(SignAnswer::Done);
        }),
        ("lines", |app| {
            let token = "GITHUB_TOKEN";
            let there = || json!({ "task": remote(json!({})) });
            chat(
                app,
                TASK,
                620.0,
                vec![
                    answered(token, "saved", json!({})),
                    answered(token, "saved", json!({ "kept": true })),
                    answered(token, "declined", json!({})),
                    answered(token, "used", json!({ "kept": true })),
                    answered(token, "used", json!({ "kept": true, "auto": true })),
                    answered(token, "used", json!({ "machine": "remotebox" })),
                    answered(token, "used", there()),
                    answered(token, "declined", there()),
                    answered("SIGN_IN", "signed_in", json!({ "signIn": "GitHub" })),
                    answered("SIGN_IN", "used", json!({ "signIn": "Claude" })),
                    answered("SIGN_IN", "declined", json!({ "signIn": "Vercel" })),
                    answered("SIGN_IN", "signed_in", json!({ "signIn": "GitHub", "task": flaky() })),
                    ask(token, json!({ "bot": true })),
                ],
            );
            let mut asked = event_json(BOT, "b", 90, ask(token, json!({ "bot": true })));
            app.store.open(BOT).load = Load::Ready;
            app.store.event("agent_event", &asked);
            asked["id"] = json!("b2");
            asked["payload"]["signIn"] = json!({ "service": "GitHub" });
            app.store.event("agent_event", &asked);
        }),
    ]);
}

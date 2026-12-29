use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use ui_base::App;
use ui_base::dray_core::servers::ServerStatus;
use ui_base::dray_core::vault::{Keeper::*, VaultState::*};
use ui_base::rune::Tx;

use crate::fixture::{fill, machine, status, vault_is};
use crate::*;

/// Every call made, as `server cmd args`.
type Calls = Arc<Mutex<Vec<(String, String, Value)>>>;

/// This machine and `remotebox`, with `answer(server, cmd, args)` behind both.
fn app(answer: impl Fn(&str, &str, &Value) -> ui_base::Reply + Send + Sync + 'static) -> (App, Calls) {
    let mut app = App::bare();
    let calls = Calls::default();
    let seen = calls.clone();
    let cmds = [
        "vault_status",
        "list_secrets",
        "unlock_vault",
        "lock_vault",
        "change_vault_passphrase",
        "reset_vault",
        "secret_delivery_key",
        "seal_secret_for",
    ];
    let answer = Arc::new(move |server: &str, cmd: &str, args: &Value| {
        seen.lock().unwrap().push((server.into(), cmd.into(), args.clone()));
        answer(server, cmd, args)
    });
    let here = answer.clone();
    app.answer_with(&cmds, move |cmd, args| here(LOCAL, cmd, args));
    app.answer_elsewhere(move |server, cmd, args| answer(server, cmd, args));
    machine(&mut app, "remotebox", "remotebox", "there");
    (app, calls)
}

/// Both machines hold NPM_TOKEN; each has one of its own.
fn both(app: &mut App) {
    vault_is(app, LOCAL, Keychain, Open);
    vault_is(app, "remotebox", Passphrase, Open);
}

fn saved(server: &str, cmd: &str, _: &Value) -> ui_base::Reply {
    let own = if server == LOCAL {
        "GITHUB_TOKEN"
    } else {
        "RESEND_API_KEY"
    };
    match cmd {
        "vault_status" => Ok(status(Passphrase, Open)),
        "list_secrets" => Ok(json!([{ "name": own }, { "name": "NPM_TOKEN" }])),
        _ => Err(format!("unasked: {cmd}").into()),
    }
}

fn count(calls: &Calls, cmd: &str) -> usize {
    calls.lock().unwrap().iter().filter(|c| c.1 == cmd).count()
}

#[test]
fn a_new_passphrase_needs_eight_characters_and_its_own_repeat() {
    let problem = |p, r| passphrase_problem(p, r);
    assert_eq!(problem("", ""), Some("At least 8 characters".into()));
    assert_eq!(problem("1234567", "1234567"), Some("At least 8 characters".into()));
    assert_eq!(problem("12345678", "1234567"), Some("Passphrases differ".into()));
    assert_eq!(problem("12345678", "12345678"), None);
    // JavaScript's length: an emoji is two.
    assert_eq!(problem("🔑🔑🔑🔑", "🔑🔑🔑🔑"), None);
}

#[test]
fn a_connect_says_what_the_vault_is_and_an_old_server_that_it_has_none() {
    let (mut app, _) = app(saved);
    assert_eq!(vault(&app, LOCAL), None);
    hear(
        &mut app,
        LOCAL,
        "live_state",
        &json!({ "vault": status(Passphrase, Locked) }),
    );
    assert!(locked(&app, LOCAL));
    hear(&mut app, LOCAL, "vault_changed", &status(Passphrase, Open));
    assert!(!locked(&app, LOCAL) && vault(&app, LOCAL).is_some());
    hear(&mut app, LOCAL, "live_state", &json!({}));
    assert_eq!(vault(&app, LOCAL), None);
}

#[test]
fn a_keeper_this_build_cannot_spell_still_reads_as_a_keystore() {
    let (mut app, _) = app(saved);
    let newer = json!({ "keeper": "yubikey", "state": "locked" });
    hear(&mut app, LOCAL, "vault_changed", &newer);
    assert!(locked(&app, LOCAL) && vault(&app, LOCAL).unwrap().keeper != Passphrase);
}

#[test]
fn names_missed_are_read_when_a_card_wants_them_and_a_cloud_machines_never() {
    let (mut app, calls) = app(saved);
    hear(&mut app, LOCAL, "vault_changed", &status(Keychain, Open));
    read_missing(&mut app);
    read_missing(&mut app);
    assert_eq!(holders(&app, LOCAL, "NPM_TOKEN"), ["remotebox"]);
    assert_eq!(count(&calls, "list_secrets"), 2, "each machine once");
    app.machines.servers.list[0].cloud = true;
    hear(&mut app, "remotebox", "secrets_changed", &Value::Null);
    assert_eq!(count(&calls, "list_secrets"), 2);
}

#[test]
fn each_write_moves_the_vault_to_what_the_server_answers() {
    let (mut app, calls) = app(|_, cmd, _| {
        Ok(match cmd {
            "lock_vault" => status(Passphrase, Locked),
            "reset_vault" => status(Passphrase, NoPassphrase),
            _ => status(Passphrase, Open),
        })
    });
    lock_vault(&mut app, "remotebox", |_, done, _| assert_eq!(done, Ok(())));
    assert!(locked(&app, "remotebox") && !locked(&app, LOCAL));
    change_vault_passphrase(&mut app, "remotebox", "old one", "new one", |_, done, _| {
        assert_eq!(done, Ok(()))
    });
    assert!(!locked(&app, "remotebox"));
    reset_vault(&mut app, "remotebox", |_, done, _| assert_eq!(done, Ok(())));
    assert_eq!(vault(&app, "remotebox").unwrap().state, NoPassphrase);
    let change = json!({ "old": "old one", "new": "new one" });
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.0 == "remotebox" && c.2 == change)
    );
}

#[test]
fn a_wrong_passphrase_stays_in_the_form_beside_the_servers_words() {
    let (mut app, _) = app(|_, _, args| match args["passphrase"].as_str() {
        Some("correct horse") => Ok(status(Passphrase, Open)),
        _ => Err("wrong passphrase".into()),
    });
    hear(&mut app, LOCAL, "vault_changed", &status(Passphrase, Locked));
    fill(&mut app, "f", "wrong horse", "");
    unlock::submit(&mut app, "f", LOCAL, &mut Tx::default());
    let form = &app.part::<State>().unwrap().forms["f"];
    assert_eq!(form.error.as_deref(), Some("wrong passphrase"));
    assert!(!form.passphrase.is_empty() && form.sending.is_none() && locked(&app, LOCAL));

    fill(&mut app, "f", "correct horse", "");
    unlock::submit(&mut app, "f", LOCAL, &mut Tx::default());
    let form = &app.part::<State>().unwrap().forms["f"];
    assert!(form.error.is_none() && form.passphrase.is_empty() && !locked(&app, LOCAL));
}

#[test]
fn a_form_not_ready_or_already_sent_sends_nothing() {
    let (mut app, calls) = app(|_, _, _| Err("no".into()));
    hear(&mut app, LOCAL, "vault_changed", &status(Passphrase, Locked));
    fill(&mut app, "f", "", "");
    unlock::submit(&mut app, "f", LOCAL, &mut Tx::default());
    fill(&mut app, "f", "correct horse", "");
    fixture::sending(&mut app, "f");
    unlock::submit(&mut app, "f", LOCAL, &mut Tx::default());

    hear(&mut app, LOCAL, "vault_changed", &status(Passphrase, NoPassphrase));
    fill(&mut app, "g", "correct horse", "correct house");
    unlock::submit(&mut app, "g", LOCAL, &mut Tx::default());
    assert_eq!(count(&calls, "unlock_vault"), 0);
}

#[test]
fn a_keystores_unlock_sends_an_empty_passphrase() {
    let (mut app, calls) = app(|_, _, _| Ok(status(SecretService, Open)));
    hear(&mut app, LOCAL, "vault_changed", &status(SecretService, Locked));
    fill(&mut app, "f", "", "");
    unlock::submit(&mut app, "f", LOCAL, &mut Tx::default());
    let calls = calls.lock().unwrap();
    let sent = calls.iter().find(|c| c.1 == "unlock_vault").unwrap();
    assert_eq!(sent.2, json!({ "passphrase": "" }));
}

#[test]
fn a_form_gone_while_its_server_answered_is_not_brought_back() {
    let (mut app, _) = app(|_, _, _| Ok(status(Passphrase, Open)));
    unlock::submit(&mut app, "gone", LOCAL, &mut Tx::default());
    assert!(app.part::<State>().is_none_or(|s| s.forms.is_empty()));
}

#[test]
fn a_late_answer_leaves_a_form_opened_since_alone() {
    let (mut app, _) = app(|_, _, _| Err("no".into()));
    let of = |app: &App| {
        let form = &app.part::<State>().unwrap().forms["f"];
        (form.sending.clone(), form.passphrase.is_empty(), form.error.clone())
    };
    fixture::sending(&mut app, "f");
    let old = of(&app).0.unwrap();
    app.part_mut::<State>().forms.clear();
    fill(&mut app, "f", "correct horse", "");
    for again in [false, true] {
        if again {
            fixture::sending(&mut app, "f");
        }
        unlock::landed(&mut app, "f", LOCAL, &old, Ok(()));
        unlock::landed(&mut app, "f", LOCAL, &old, Err("wrong passphrase".into()));
        let (sending, empty, error) = of(&app);
        assert_eq!((sending.is_some(), empty, error), (again, false, None));
    }
}

#[test]
fn names_on_other_machines_are_offered_open_vaults_first() {
    let (mut app, _) = app(saved);
    machine(&mut app, "third", "third", "elsewhere");
    both(&mut app);
    vault_is(&mut app, "third", Passphrase, Open);
    assert_eq!(holders(&app, "third", "NPM_TOKEN"), [LOCAL, "remotebox"]);
    vault_is(&mut app, LOCAL, Passphrase, Locked);
    assert_eq!(holders(&app, "third", "NPM_TOKEN"), ["remotebox", LOCAL]);
    assert_eq!(holders(&app, "third", "GITHUB_TOKEN"), [LOCAL]);
    assert!(holders(&app, "third", "MISSING").is_empty());
}

#[test]
fn a_card_lists_every_other_machines_names_and_its_own_only_when_asked() {
    let (mut app, _) = app(saved);
    both(&mut app);
    let of = |with_here| {
        let rows = saved_elsewhere(&app, LOCAL, with_here);
        rows.into_iter()
            .map(|s| format!("{} {}", s.server, s.name))
            .collect::<Vec<_>>()
    };
    assert_eq!(of(false), ["remotebox RESEND_API_KEY", "remotebox NPM_TOKEN"]);
    assert_eq!(of(true)[..2], ["local GITHUB_TOKEN", "local NPM_TOKEN"]);
}

#[test]
fn a_machine_out_of_reach_or_too_old_is_no_source() {
    let (mut app, calls) = app(|server, cmd, args| match (server, cmd) {
        ("remotebox", "vault_status") => Err("unknown command `vault_status`".into()),
        _ => saved(server, cmd, args),
    });
    both(&mut app);
    assert!(saved_elsewhere(&app, LOCAL, false).is_empty(), "too old to seal");
    assert!(
        !calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.0 == "remotebox" && c.1 == "list_secrets")
    );

    // Nor can a card there be answered: it mints no key.
    hear(&mut app, "remotebox", "live_state", &json!({}));
    assert!(holders(&app, "remotebox", "NPM_TOKEN").is_empty());
    vault_is(&mut app, "remotebox", Passphrase, Open);
    assert_eq!(holders(&app, "remotebox", "NPM_TOKEN"), [LOCAL]);

    app.machines.servers.list[0].cloud = true;
    assert_eq!(
        saved_elsewhere(&app, "remotebox", true).len(),
        2,
        "Cloud is never listed"
    );
    app.machines.servers.list[0].cloud = false;
    app.machines.servers.list[0].status = ServerStatus::Disconnected;
    assert_eq!(saved_elsewhere(&app, "remotebox", true).len(), 2, "nor one offline");
}

#[test]
fn a_machine_that_does_not_answer_is_asked_three_times() {
    let failures = Arc::new(Mutex::new(2));
    let left = failures.clone();
    let (mut app, calls) = app(move |server, cmd, args| {
        let mut left = left.lock().unwrap();
        if cmd == "list_secrets" && *left > 0 {
            *left -= 1;
            return Err("the server closed the connection".into());
        }
        saved(server, cmd, args)
    });
    vault_is(&mut app, "remotebox", Passphrase, Open);
    assert_eq!(count(&calls, "list_secrets"), 3);
    vault_is(&mut app, LOCAL, Keychain, Open);
    assert_eq!(holders(&app, LOCAL, "NPM_TOKEN"), ["remotebox"]);

    *failures.lock().unwrap() = 9;
    hear(&mut app, "remotebox", "secrets_changed", &Value::Null);
    assert_eq!(count(&calls, "list_secrets"), 3 + 1 + 3, "then left alone");
    assert_eq!(
        holders(&app, LOCAL, "NPM_TOKEN"),
        ["remotebox"],
        "and keeps what it had"
    );
}

#[test]
fn a_value_is_sealed_where_it_is_kept_to_the_cards_own_key() {
    let (mut app, calls) = app(|_, cmd, _| {
        Ok(match cmd {
            "secret_delivery_key" => json!("key"),
            _ => json!({ "sealed": "x" }),
        })
    });
    seal_from(
        &mut app,
        "there",
        "r1",
        "GH_TOKEN",
        LOCAL,
        "GITHUB_TOKEN",
        |_, sealed, _| {
            let sealed = sealed.unwrap();
            assert_eq!(
                (sealed.request_id.as_str(), sealed.sealed),
                ("r1", json!({ "sealed": "x" }))
            );
        },
    );
    let calls = calls.lock().unwrap();
    let wanted = [
        (
            "remotebox",
            "secret_delivery_key",
            json!({ "sessionId": "there", "requestId": "r1" }),
        ),
        (
            LOCAL,
            "seal_secret_for",
            json!({ "name": "GITHUB_TOKEN", "publicKey": "key", "asked": "GH_TOKEN" }),
        ),
    ];
    let calls: Vec<_> = calls
        .iter()
        .map(|(s, c, a)| (s.as_str(), c.as_str(), a.clone()))
        .collect();
    assert_eq!(calls, wanted);
}

#[test]
fn a_refusal_to_seal_names_the_machine_as_the_reader_does() {
    let (mut app, _) = app(|_, cmd, _| match cmd {
        "seal_secret_for" => Err("the vault on that machine is locked".into()),
        _ => Ok(json!("key")),
    });
    let heard = Arc::new(Mutex::new(String::new()));
    let said = heard.clone();
    seal_from(&mut app, "here", "r1", "A", "remotebox", "A", move |_, sealed, _| {
        *said.lock().unwrap() = sealed.unwrap_err();
    });
    assert_eq!(*heard.lock().unwrap(), "the vault on remotebox is locked");
}

#[test]
fn an_event_is_the_vault_of_the_server_that_sent_it() {
    let (mut app, _) = app(saved);
    app.use_parts(&[&Vaults]);
    app.heard_from(
        "remotebox",
        "vault_changed",
        status(Passphrase, Locked),
        &mut Tx::default(),
    );
    assert!(locked(&app, "remotebox") && vault(&app, LOCAL).is_none());
}

#[test]
fn a_wait_counts_down_on_whichever_clock_is_further_along() {
    use std::time::{Duration, Instant, SystemTime};
    let wait = crate::wait::Wait {
        ms: 60_000,
        wall: SystemTime::now(),
        steady: Instant::now(),
    };
    let left = |wall: i64, steady: u64| {
        let by = Duration::from_millis(wall.unsigned_abs());
        let wall = if wall < 0 { wait.wall - by } else { wait.wall + by };
        wait.left(wall, wait.steady + Duration::from_millis(steady))
    };
    assert_eq!(left(10_000, 10_000), 50_000);
    assert_eq!(left(90_000, 90_000), 0);
    assert_eq!(left(-1_000_000, 60_000), 0, "a clock set back");
    assert_eq!(left(60_000, 200), 0, "a sleep the steady one missed");
}

#[test]
fn a_wait_reads_in_minutes_then_seconds_rounded_up_and_back_again() {
    let said = |ms| too_many_tries(ms);
    assert_eq!(said(240_000), "Too many tries. Try again in 4 min.");
    assert_eq!(said(180_001), "Too many tries. Try again in 4 min.");
    assert_eq!(said(60_000), "Too many tries. Try again in 1 min.");
    assert_eq!(said(58_200), "Too many tries. Try again in 59 sec.");
    let read = crate::wait::wait_said;
    assert_eq!(read(&said(240_000)), Some(240_000));
    assert_eq!(read(&format!("Error: {}", said(45_000))), Some(45_000));
    assert_eq!(read("wrong passphrase"), None);
}

#[test]
fn a_vault_that_waits_says_so_until_its_status_says_otherwise() {
    let (mut app, _) = app(saved);
    let mut waiting = status(Passphrase, Locked);
    waiting["retryAfterMs"] = json!(90_000);
    hear(&mut app, LOCAL, "vault_changed", &waiting);
    assert!((80_000..=90_000).contains(&vault_wait(&app, LOCAL)));
    assert!(note_wait(&mut app, LOCAL, "Too many tries. Try again in 5 min."));
    assert!(vault_wait(&app, LOCAL) <= 90_000, "the status is the closer of the two");
    assert!(!note_wait(&mut app, LOCAL, "wrong passphrase"));
    hear(&mut app, LOCAL, "vault_changed", &status(Passphrase, Open));
    assert_eq!(vault_wait(&app, LOCAL), 0);
}

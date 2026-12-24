//! The limit on wrong vault passphrases (#2488), over the calls clients make.
//! Its own test binary, since it moves `DRAY_HOME` for the whole process.

use ade_lib::sink::Sink;
use ade_lib::{secrets, vault};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const RIGHT: &str = "a made-up passphrase";

async fn unlock(passphrase: &str, sink: &Sink) -> Result<(), String> {
    let said = secrets::unlock_vault(passphrase.into(), sink.clone()).await;
    said.map(drop).map_err(|e| format!("{e:?}"))
}

async fn change(old: &str, sink: &Sink) -> Result<(), String> {
    let said = secrets::change_vault_passphrase(old.into(), "another made-up one".into(), sink.clone()).await;
    said.map(drop).map_err(|e| format!("{e:?}"))
}

fn refused(said: Result<(), String>) -> bool {
    said.is_err_and(|e| e.starts_with("Too many tries. Try again in "))
}

fn wrong(said: Result<(), String>) -> bool {
    said.is_err_and(|e| e == "wrong passphrase")
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_tries_are_counted_once_for_every_way_of_trying() {
    let root = std::env::temp_dir().join(format!("dray-vault-tries-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&root).unwrap();
    std::env::set_var("DRAY_HOME", &root);
    std::env::set_var("DRAY_NO_ANALYTICS", "1");
    std::env::set_var("DRAY_VAULT_KEEPER", "passphrase");
    let file = root.join("secrets/vault-tries.json");
    let kept = || serde_json::from_slice::<Value>(&std::fs::read(&file).unwrap()).unwrap();
    let told = Arc::new(Mutex::new(Vec::new()));
    let sink = Sink::new({
        let told = told.clone();
        move |event, payload| {
            if event == "vault_changed" {
                told.lock().unwrap().push(payload);
            }
        }
    });
    // A count left by a run before this one, whose wait is long over.
    std::fs::create_dir_all(root.join("secrets")).unwrap();
    std::fs::write(&file, json!({ "wrong": 9, "at": 1 }).to_string()).unwrap();
    vault::start().await;
    assert_eq!(vault::status().retry_in, None, "an old wait is over");

    unlock(RIGHT, &sink).await.expect("a first passphrase");
    assert!(!file.exists(), "a first passphrase starts the count over");
    secrets::save_secret("MADE_UP".into(), "made-up-value".into(), None, sink.clone()).await.unwrap();
    vault::lock().await.unwrap();

    for n in 1..5 {
        assert!(wrong(unlock("wrong", &sink).await), "try {n}");
    }
    assert_eq!(kept()["wrong"], 4);
    unlock(RIGHT, &sink).await.expect("four wrong ones stop nothing");
    assert!(!file.exists(), "the right one resets the count");

    // Eight at once over two ways in: five are judged, the rest meet the wait.
    let tries = (0..8).map(|n| {
        let sink = sink.clone();
        tokio::spawn(async move { if n % 2 == 0 { unlock("wrong", &sink).await } else { change("wrong", &sink).await } })
    });
    let said: Vec<_> = futures_util::future::join_all(tries).await.into_iter().map(|s| s.unwrap()).collect();
    assert_eq!(said.iter().filter(|s| wrong((*s).clone())).count(), 4, "{said:?}");
    assert_eq!(said.iter().filter(|s| refused((*s).clone())).count(), 4, "{said:?}");
    assert_eq!(kept()["wrong"], 5, "a refused try isn't counted");

    let at = kept()["at"].clone();
    assert!(refused(unlock(RIGHT, &sink).await), "the right one waits too");
    assert!(refused(change(RIGHT, &sink).await), "whichever way it is tried");
    assert_eq!((kept()["wrong"].clone(), kept()["at"].clone()), (json!(5), at), "and moves nothing");
    assert!(vault::status().retry_in.is_some_and(|s| (50..=60).contains(&s)));
    assert!(told.lock().unwrap().last().unwrap()["retryIn"].is_u64(), "every client hears of the wait");

    assert!(vault::is_open(), "a wait locks nothing");
    secrets::save_secret("OTHER".into(), "made-up-value".into(), None, sink.clone()).await.expect("an open vault saves");

    vault::lock().await.unwrap();
    let saved = secrets::save_secret("THIRD".into(), "made-up-value".into(), Some(RIGHT.into()), sink.clone()).await;
    assert!(refused(saved.map_err(|e| format!("{e:?}"))), "a card's own passphrase shares the wait");

    secrets::reset_vault(sink.clone()).await.expect("Reset vault works during a wait");
    assert_eq!(vault::status().retry_in, None);
    unlock("a new made-up one", &sink).await.expect("and a new passphrase is taken at once");
    let _ = std::fs::remove_dir_all(&root);
}

//! Who starts with Dray Bot: a build with the `dray-bot` feature, once, and
//! never `dray-serve`. Its own test binary, since it sets `DRAY_HOME`.

use ade_lib::bots::{delete_bot, list_bots};
use ade_lib::sink::Sink;

#[tokio::test]
async fn a_new_home_gets_dray_bot_once_and_only_from_the_app() {
    let home = std::env::temp_dir().join(format!("dray-first-bot-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("DRAY_HOME", &home);
    let list = || async { list_bots().await.ok().unwrap() };

    let made = list().await;
    if cfg!(feature = "dray-bot") {
        assert_eq!(made.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Dray Bot"]);
        assert_eq!(list().await.len(), 1, "asked twice, made once");
        delete_bot(made[0].id.clone(), Sink::new(|_, _| {})).await.ok().unwrap();
    }
    assert!(list().await.is_empty(), "none in dray-serve, and a deleted one stays gone");
    std::fs::remove_dir_all(&home).ok();
}

//! A bot's space, kept in its server's own list from being made to its space's
//! rename and removal. Its own test binary, since it sets `DRAY_HOME`.

use ade_lib::bots::{create_bot, list_bots, set_bot_space, Bot};
use ade_lib::projects::retag_space;
use ade_lib::sink::Sink;

async fn spaces() -> Vec<(String, Option<String>)> {
    let bots = list_bots().await.ok().unwrap().into_iter().filter(|b| b.name != "Dray Bot");
    bots.inspect(|b| assert!(b.takes_space)).map(|b| (b.name, b.space)).collect()
}

fn filed(list: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
    list.iter().map(|(name, space)| (name.to_string(), space.map(Into::into))).collect()
}

#[tokio::test]
async fn a_bot_is_made_in_a_space_filed_renamed_with_it_and_let_go() {
    let home = std::env::temp_dir().join(format!("dray-bot-spaces-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("DRAY_HOME", &home);
    let sink = || Sink::new(|_, _| {});
    let make = |name: &str, space: Option<&str>| create_bot(name.into(), None, space.map(Into::into));

    let work: Bot = make("Work Bot", Some("Work")).await.ok().unwrap();
    let free = make("Free Bot", None).await.ok().unwrap();
    make("Blank Bot", Some("  ")).await.ok().unwrap();
    assert_eq!(work.space.as_deref(), Some("Work"));
    assert_eq!(spaces().await, filed(&[("Work Bot", Some("Work")), ("Free Bot", None), ("Blank Bot", None)]));

    set_bot_space(free.id, Some("Home".into()), sink()).await.ok().unwrap();
    retag_space("Work", Some("Office".into()), sink()).await.ok().unwrap();
    assert_eq!(spaces().await, filed(&[("Work Bot", Some("Office")), ("Free Bot", Some("Home")), ("Blank Bot", None)]));

    retag_space("Office", None, sink()).await.ok().unwrap();
    assert_eq!(spaces().await, filed(&[("Work Bot", None), ("Free Bot", Some("Home")), ("Blank Bot", None)]));
    let kept = std::fs::read_to_string(home.join("bots.json")).unwrap();
    assert!(!kept.contains("takesSpace"), "said on a read, never saved");
    std::fs::remove_dir_all(&home).ok();
}

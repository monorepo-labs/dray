use super::*;
use crate::acts::Ask;
use crate::fixture::run;

fn draft(id: &str, prompt: &str) -> Draft {
    let saved = json!({
        "id": id, "prompt": prompt, "projectPath": "/repo", "created": "2026-01-01T00:00:00Z",
        "harness": "claude_code", "effort": "some new rung", "fast": true,
    });
    serde_json::from_value(saved).expect("a draft")
}

fn store(drafts: &[Draft]) -> Store {
    let mut store = Store::default();
    let effects = store.reload_drafts();
    run(&mut store, effects, |_, _, _| Ok(json!(drafts)));
    store
}

fn prompts(store: &Store) -> Vec<(&str, &str)> {
    store
        .drafts
        .list()
        .iter()
        .map(|d| (d.id.as_str(), d.prompt.as_str()))
        .collect()
}

/// The one command out now.
fn only(mut effects: Vec<Effect>) -> Ask {
    assert_eq!(effects.len(), 1);
    match effects.remove(0) {
        Effect::Ask(ask) => ask,
        _ => panic!("not a command"),
    }
}

fn wait(effects: Vec<Effect>, store: &mut Store) -> Vec<Effect> {
    effects
        .into_iter()
        .flat_map(|e| match e {
            Effect::Later(delay, then) => {
                assert_eq!(delay, SAVE_DELAY);
                then(store)
            }
            other => vec![other],
        })
        .collect()
}

#[test]
fn a_draft_is_named_by_its_first_line_and_keeps_picks_nobody_here_can_spell() {
    assert_eq!(draft("a", "\n  Fix it \nnow").title(), "Fix it");
    assert_eq!(draft("a", " \n ").title(), "Empty draft");
    let d = draft("a", "x");
    assert_eq!(d.pick::<bool>("fast"), Some(true));
    assert_eq!(d.pick::<dray_core::models::Effort>("effort"), None);
    assert_eq!(json!(d)["effort"], "some new rung");
    assert_eq!(key("a"), "draft:a");
}

#[test]
fn a_draft_is_listed_only_once_it_is_on_disk() {
    let mut store = store(&[]);
    let effects = store.save_draft(draft("a", "one"));
    let (_, said) = run(&mut store, effects, |_, _, _| Err("disk full".into()));
    assert_eq!(said, ["hold 1", "release 1 false", "fail: disk full"]);
    assert!(prompts(&store).is_empty());
    let effects = store.save_draft(draft("a", "one"));
    let (_, said) = run(&mut store, effects, |_, _, _| Ok(Value::Null));
    assert_eq!(said, ["hold 2", "release 2 true"]);
    assert_eq!(prompts(&store), [("a", "one")]);
}

#[test]
fn typing_is_written_once_it_settles_and_drawn_then() {
    let mut store = store(&[draft("a", "one")]);
    assert!(
        store.update_draft("a", |d| d.prompt = "one".into()).is_empty(),
        "nothing changed"
    );
    let first = store.update_draft("a", |d| d.prompt = "two".into());
    let second = store.update_draft("a", |d| d.prompt = "three".into());
    assert_eq!(prompts(&store), [("a", "one")]);
    assert_eq!(store.drafts.get("a").unwrap().prompt, "three");
    assert!(wait(first, &mut store).is_empty(), "typed over");
    let saved = only(wait(second, &mut store));
    assert_eq!(saved.args["draft"]["prompt"], "three");
    assert_eq!(prompts(&store), [("a", "three")]);
}

#[test]
fn writes_go_one_at_a_time_in_the_order_they_were_made() {
    let mut store = store(&[draft("a", "one")]);
    let typed = store.update_draft("a", |d| d.prompt = "two".into());
    let save = only(wait(typed, &mut store));
    assert!(store.remove_draft("a").is_empty(), "held behind the save");
    let delete = only(save.answer(&mut store, Ok(Value::Null)));
    assert_eq!(delete.cmd, "delete_draft");
    assert!(prompts(&store).is_empty());
}

#[test]
fn a_read_never_reverts_what_is_newer_here() {
    let mut store = store(&[draft("a", "one"), draft("b", "one"), draft("c", "one")]);
    let read = only(store.reload_drafts());
    let typed = store.update_draft("a", |d| d.prompt = "typing".into());
    let queued = store.update_draft("b", |d| d.prompt = "queued".into());
    assert!(wait(queued, &mut store).is_empty(), "behind the read");
    assert!(store.remove_draft("c").is_empty());
    let file = json!([
        draft("a", "one"),
        draft("b", "one"),
        draft("c", "one"),
        draft("d", "new")
    ]);
    let next = read.answer(&mut store, Ok(file));
    assert_eq!(prompts(&store), [("a", "typing"), ("b", "queued"), ("d", "new")]);
    let (calls, _) = run(&mut store, next, |_, _, _| Ok(Value::Null));
    assert_eq!(calls.len(), 2);
    assert_eq!(wait(typed, &mut store).len(), 1);
}

#[test]
fn a_draft_the_command_line_took_parks_its_edit_and_gets_it_back() {
    let mut store = store(&[draft("a", "one")]);
    store.open_draft(Some("a"));
    let typed = store.update_draft("a", |d| d.prompt = "two".into());
    let effects = store.reload_drafts();
    run(&mut store, effects, |_, _, _| Ok(json!([])));
    assert!(prompts(&store).is_empty());
    assert_eq!(store.drafts.open(), None);
    assert!(wait(typed, &mut store).is_empty(), "its server refuses the save now");
    let effects = store.reload_drafts();
    let (calls, _) = run(&mut store, effects, |_, cmd, _| {
        Ok(if cmd == "list_drafts" {
            json!([draft("a", "one")])
        } else {
            Value::Null
        })
    });
    assert_eq!(prompts(&store), [("a", "two")]);
    assert!(calls[1].starts_with("save_draft"));
}

#[test]
fn a_draft_left_empty_goes_and_one_being_sent_does_not() {
    let mut store = store(&[draft("a", "one"), draft("b", " ")]);
    assert!(store.open_draft(Some("b")).is_empty());
    assert!(store.open_draft(Some("b")).is_empty(), "still on it");
    assert_eq!(store.close_draft().map(|d| d.id), Some("b".into()));
    assert_eq!(prompts(&store).len(), 2);
    store.open_draft(Some("b"));
    assert_eq!(only(store.open_draft(Some("a"))).cmd, "delete_draft");
    assert_eq!(prompts(&store), [("a", "one")]);
    assert!(store.open_draft(None).is_empty(), "it has text");
}

#[test]
fn each_save_answers_for_itself_whoever_carried_it() {
    let mut store = store(&[]);
    let mut first = store.save_draft(draft("a", "one"));
    let second = store.save_draft(draft("b", "two"));
    assert!(matches!(second[..], [Effect::Hold(2)]), "waiting its turn");
    assert!(matches!(first.remove(0), Effect::Hold(1)));
    let after = only(first).answer(&mut store, Err("disk full".into()));
    let (calls, said) = run(&mut store, after, |_, _, _| Ok(Value::Null));
    assert_eq!(calls.len(), 1);
    assert_eq!(said, ["release 1 false", "fail: disk full", "release 2 true"]);
    assert_eq!(prompts(&store), [("b", "two")]);
}

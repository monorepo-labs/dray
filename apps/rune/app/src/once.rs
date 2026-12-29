//! What several parts could each say is said once.

use rune::{ElementInfo, Tx};
use ui_base::store::Agent;
use ui_base::{Action, App, Page, json, snapshot};

use crate::world;

const WHY: &str = "Claude Code isn't installed, so this session can't start.";

/// How often the window says the agent is missing, with the app put somewhere by `go`.
fn said(go: impl FnOnce(&mut App)) -> usize {
    let mut app = App::bare();
    world::fill(&mut app);
    let agent = json!({ "harness": "claude_code", "available": false, "label": "Claude Code", "reason": WHY,
        "installCommand": "install", "docsUrl": "https://example.com", "loginCommand": "", "loginHint": null, "acp": null });
    let agent: Agent = serde_json::from_value(agent).expect("an agent");
    app.store.agents = Some(vec![agent]);
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    go(&mut app);
    let mut rt = snapshot::headless(app);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    let shown = |e: &ElementInfo| e.visible[2] > 0.0 && e.text.as_deref() == Some(WHY);
    rt.elements().iter().filter(|e| shown(e)).count()
}

#[test]
fn a_missing_agent_is_said_once() {
    assert_eq!(said(|_| ()), 1, "a new task");
    let first = |app: &mut App| {
        let mut bot = app.store.bots[0].clone();
        (bot.id, bot.path) = ("fresh".into(), "/bots/fresh".into());
        bot.greeting = vec!["Hello".into()];
        app.store.bots.push(bot);
        app.act(Action::OpenBot("fresh".into()), &mut Tx::default());
        assert!(app.welcome_bot().is_some());
    };
    assert_eq!(said(first), 1, "a bot's first chat");
}

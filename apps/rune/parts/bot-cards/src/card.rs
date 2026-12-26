//! What a merge card says, and what its chat says about it (`lib/mergeCard.ts`,
//! `lib/issueCard.ts`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ui_base::App;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, BackgroundTask};
use ui_base::servers::LOCAL;
use ui_base::store::place::qualify;
use ui_base::turns::Event;
use ui_prs::slug_key;

use crate::state;

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// The event that posted it.
    pub id: String,
    pub task: String,
    pub title: String,
    /// Where its pull request is read and merged: the task's own checkout, or
    /// for a task on another machine the repo's `github:` or `gitlab:` key,
    /// since that checkout is there and may be gone.
    pub repo: String,
    pub branch: String,
    pub number: u64,
    pub url: String,
    /// Its task runs where the chat does.
    pub beside: bool,
}

impl Card {
    /// As the chat `event` is in knows it, `server` being that chat's: its paths
    /// are that machine's own, and its `gh` reads another's by the repo's key.
    pub fn read(event: &AgentEvent, server: &str) -> Option<Card> {
        let P::MergeCard {
            task_id,
            title,
            project_path,
            branch,
            number,
            url,
            repo,
            machine,
            ..
        } = &event.payload
        else {
            return None;
        };
        let elsewhere = repo.as_deref().filter(|r| !r.is_empty());
        Some(Card {
            id: event.id.clone(),
            task: task_id.clone(),
            title: title.clone(),
            repo: match elsewhere.map(slug_key) {
                None => qualify(project_path, server),
                Some(key) if server == LOCAL => key,
                Some(key) => qualify(&format!("/{key}"), server),
            },
            beside: machine.as_deref().is_none_or(str::is_empty),
            branch: branch.clone(),
            number: *number,
            url: url.clone(),
        })
    }
}

/// What a chat's log says about the cards in it.
#[derive(Default)]
pub struct Facts {
    /// The reader's own messages since each merge card.
    pub after: HashMap<String, usize>,
    /// Each issue card's issues already handed to the agent.
    pub starts: HashMap<String, HashSet<u64>>,
    /// Where the merge cards' pull requests are read.
    pub repos: Vec<String>,
}

impl Facts {
    fn read(events: &[Event], server: &str) -> Facts {
        let mut facts = Facts::default();
        let mut said = 0;
        for event in events.iter().rev() {
            match &event.payload {
                // A report-back and a bot's message carry `from`, and a kickoff is Dray's own.
                P::UserMessage {
                    from: None,
                    kickoff: false,
                    ..
                } => said += 1,
                P::MergeCard { .. } => {
                    facts.after.insert(event.id.clone(), said);
                    let repo = Card::read(event, server).map(|card| card.repo);
                    facts.repos.extend(repo.filter(|r| !facts.repos.contains(r)));
                }
                P::IssueApproved { card_id, number } => {
                    facts.starts.entry(card_id.clone()).or_default().insert(*number);
                }
                _ => {}
            }
        }
        facts
    }
}

/// The facts of `session`'s chat, worked out once for each change to it.
pub fn facts(app: &App, session: &str) -> Rc<Facts> {
    let Some(chat) = app.store.chats.get(session) else {
        return Rc::default();
    };
    let mut held = state(app).facts.borrow_mut();
    if let Some((version, facts)) = held.get(session)
        && *version == chat.version
    {
        return facts.clone();
    }
    held.retain(|id, _| app.store.chats.contains_key(id));
    let facts = Rc::new(Facts::read(&chat.events, &app.wire().server_of_session(session)));
    held.insert(session.into(), (chat.version, facts.clone()));
    facts
}

/// What a card says beside the orb for work left running past the task's turn:
/// the one job's name, else how many. `None` once none runs.
pub fn running_label(tasks: &[BackgroundTask]) -> Option<String> {
    match tasks {
        [] => None,
        [one] if !one.description.trim().is_empty() => Some(one.description.trim().into()),
        many => Some(many.len().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ui_base::store::fixture::event_json;
    use ui_base::turns::Transcript;
    use ui_base::{Value, json};

    use super::*;

    fn log(payloads: Vec<Value>) -> Vec<Event> {
        let read = |(i, p)| {
            let event = event_json("s", &format!("e{i}"), i as u64, p);
            Arc::new(serde_json::from_value(event).expect("an event"))
        };
        payloads.into_iter().enumerate().map(read).collect()
    }

    fn card() -> Value {
        json!({ "type": "merge_card", "taskId": "t", "title": "Fix", "projectPath": "/repo", "branch": "b", "number": 7, "url": "u" })
    }

    fn said() -> Value {
        json!({ "type": "user_message", "text": "hi" })
    }

    fn with(mut to: Value, more: Value) -> Value {
        if let (Some(to), Value::Object(more)) = (to.as_object_mut(), more) {
            to.extend(more);
        }
        to
    }

    #[test]
    fn only_the_readers_own_messages_count_after_a_card() {
        let events = log(vec![
            said(),
            card(),
            said(),
            with(said(), json!({ "from": { "sessionId": "t", "title": "Fix" } })),
            with(said(), json!({ "kickoff": true })),
            card(),
            said(),
        ]);
        let after = Facts::read(&events, LOCAL).after;
        assert_eq!((after["e1"], after["e5"]), (2, 1));
    }

    #[test]
    fn a_card_nothing_followed_counts_none() {
        assert_eq!(Facts::read(&log(vec![said(), card()]), LOCAL).after["e1"], 0);
    }

    fn repo_of(more: Value) -> String {
        repo_on(LOCAL, more)
    }

    fn repo_on(server: &str, more: Value) -> String {
        let events = log(vec![with(card(), more)]);
        Card::read(&events[0], server).expect("a card").repo
    }

    #[test]
    fn a_card_in_a_chat_elsewhere_is_read_through_that_machine() {
        assert_eq!(repo_on("box", json!({ "projectPath": "/a" })), "dray://box/a");
        let slug = json!({ "machine": "sandbox", "repo": "o/r" });
        assert_eq!(repo_on("box", slug), "dray://box/github:o/r");
    }

    #[test]
    fn a_card_reads_its_own_checkout_and_another_machines_by_slug() {
        assert_eq!(repo_of(json!({ "projectPath": "/a" })), "/a");
        assert_eq!(repo_of(json!({ "machine": "sandbox", "repo": "o/r" })), "github:o/r");
        // A GitLab task's key stays as it is.
        let key = "gitlab:gitlab.example.com/acme/platform/app";
        assert_eq!(repo_of(json!({ "machine": "sandbox", "repo": key })), key);
    }

    #[test]
    fn a_chat_names_each_repo_once() {
        let at = |path: &str| with(card(), json!({ "projectPath": path }));
        let events = log(vec![at("/a"), said(), at("/a"), at("/b")]);
        let mut repos = Facts::read(&events, LOCAL).repos;
        repos.sort();
        assert_eq!(repos, ["/a", "/b"]);
    }

    #[test]
    fn running_work_is_named_when_it_is_one_job_and_counted_when_more() {
        let task = |description: &str| BackgroundTask {
            task_id: description.into(),
            task_type: "local_bash".into(),
            description: description.into(),
        };
        assert_eq!(running_label(&[task("Wait for CI")]).as_deref(), Some("Wait for CI"));
        assert_eq!(running_label(&[task(" ")]).as_deref(), Some("1"));
        assert_eq!(
            running_label(&[task("dev server"), task("Wait for CI")]).as_deref(),
            Some("2")
        );
        assert_eq!(running_label(&[]), None);
    }

    #[test]
    fn each_issue_card_keeps_its_own_started_issues() {
        let approve = |card: &str, number: u64| json!({ "type": "issue_approved", "cardId": card, "number": number });
        let issues = || json!({ "type": "issue_card", "repo": "acme/app", "issues": [] });
        let events = log(vec![
            issues(),
            approve("e0", 2),
            issues(),
            approve("e2", 1),
            approve("e0", 3),
        ]);
        let starts = Facts::read(&events, LOCAL).starts;
        assert_eq!(starts["e0"], HashSet::from([2, 3]));
        assert_eq!(starts["e2"], HashSet::from([1]));
    }

    #[test]
    fn a_card_sits_outside_the_turns_work_and_an_approval_draws_nothing() {
        let issues = json!({ "type": "issue_card", "repo": "acme/app", "issues": [] });
        let approved = json!({ "type": "issue_approved", "cardId": "e2", "number": 1 });
        let text = json!({ "type": "assistant_text", "text": "a" });
        let events = log(vec![said(), text, issues, card(), approved]);
        let built = Transcript::build(&events, false, &HashSet::new());
        let turn = &built.turns[0];
        let cards: Vec<_> = turn.cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(cards, ["e2", "e3"]);
        let work: Vec<_> = turn.work.iter().filter(|w| w.draws()).map(|w| w.key()).collect();
        assert_eq!(work, ["e1"]);
    }
}

//! Which stances an agent can honour, and what it runs in place of one it
//! can't: the part of `lib/permission.ts` a send and a warm agent need.

use dray_core::events::ApprovalPolicy::{self, Auto, BypassPermissions as Bypass, Manual, Plan};
use dray_core::harness::Harness;

use crate::App;

/// `None` where it takes every one.
fn honoured(app: &App, harness: Harness) -> Option<Vec<ApprovalPolicy>> {
    Some(match harness {
        Harness::ClaudeCode | Harness::Other(_) => return None,
        Harness::Codex | Harness::Fx | Harness::Grok => vec![Manual, Auto, Bypass],
        // Its gate is an extension's, set up on disk, which no stance reaches.
        Harness::Pi => vec![],
        Harness::Omp | Harness::OpenCode | Harness::Antigravity => vec![Manual, Auto, Plan, Bypass],
        Harness::Acp(_) => {
            let agents = app.store.agents.iter().flatten();
            let known = agents.filter(|a| a.harness == harness).find_map(|a| a.acp.as_ref());
            known
                .and_then(|acp| acp.stances.clone())
                .unwrap_or(vec![Manual, Bypass])
        }
    })
}

/// What a new task on `harness` starts on, for the stance picked. `plan` never
/// falls to anything freer than asking.
pub fn stance_for(app: &App, harness: Harness, mode: ApprovalPolicy) -> ApprovalPolicy {
    if honoured(app, harness).is_none_or(|all| all.contains(&mode)) {
        return mode;
    }
    match harness {
        Harness::Codex | Harness::Fx if mode == Plan => Manual,
        Harness::Codex | Harness::Fx => Auto,
        Harness::Grok if mode == Plan => Manual,
        Harness::OpenCode | Harness::Antigravity => Auto,
        Harness::Acp(_) => Manual,
        // pi runs ungated whatever it is told.
        _ => Bypass,
    }
}

/// [`stance_for`] for a send to a task that already exists. A pi task recorded
/// `plan` keeps it: pi runs it read-only, and it got there by moving from a
/// `plan` task, which must not come out able to write.
pub fn task_stance(app: &App, harness: Harness, mode: ApprovalPolicy) -> ApprovalPolicy {
    match (harness, mode) {
        (Harness::Pi, Plan) => Plan,
        _ => stance_for(app, harness, mode),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dray_core::events::ApprovalPolicy::DontAsk;
    use serde_json::json;

    fn on(harness: Harness, mode: ApprovalPolicy) -> ApprovalPolicy {
        stance_for(&App::bare(), harness, mode)
    }

    #[test]
    fn keeps_a_stance_the_harness_honours() {
        for mode in [Plan, Manual, Auto, Bypass] {
            assert_eq!(on(Harness::ClaudeCode, mode), mode);
        }
        assert_eq!(on(Harness::Codex, Manual), Manual);
        assert_eq!(on(Harness::Fx, Manual), Manual);
    }

    #[test]
    fn honours_bypass_on_fx_and_falls_dont_ask_to_auto() {
        assert_eq!(on(Harness::Fx, Bypass), Bypass);
        assert_eq!(on(Harness::Fx, DontAsk), Auto);
    }

    #[test]
    fn records_pi_as_ungated_whatever_it_inherits() {
        for mode in [Plan, Manual, Auto, DontAsk, Bypass] {
            assert_eq!(on(Harness::Pi, mode), Bypass);
        }
    }

    #[test]
    fn never_widens_an_inherited_stance_on_a_harness_that_gates() {
        for harness in [Harness::Codex, Harness::Fx, Harness::Grok] {
            assert_eq!(on(harness, Plan), Manual);
        }
        assert_eq!(on(Harness::Codex, DontAsk), Auto);
    }

    #[test]
    fn an_added_agent_asks_where_it_has_no_such_stance() {
        let harness: Harness = serde_json::from_value(json!("acp:mine")).unwrap();
        assert_eq!(on(harness, Bypass), Bypass);
        assert_eq!(on(harness, Auto), Manual);
        let mut app = App::bare();
        app.store.land_agents(json!([
            { "harness": "acp:mine", "available": true, "label": "Mine", "acp": { "stances": ["manual", "plan"] } }
        ]));
        assert_eq!(stance_for(&app, harness, Plan), Plan);
        assert_eq!(stance_for(&app, harness, Bypass), Manual);
    }

    #[test]
    fn a_pi_task_already_on_plan_stays_there() {
        let app = App::bare();
        assert_eq!(task_stance(&app, Harness::Pi, Plan), Plan);
        assert_eq!(task_stance(&app, Harness::Pi, Auto), Bypass);
        assert_eq!(task_stance(&app, Harness::Codex, Plan), Manual);
    }
}

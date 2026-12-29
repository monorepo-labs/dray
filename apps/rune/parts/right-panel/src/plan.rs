//! The plan an agent last put up for approval (`lib/plan.ts`, `PlanPanel.tsx`).
//!
//! Held in memory alone: only the request carries it, and a request is never
//! logged. It outlives its card, since a plan just approved is one to read.

use rune::{El, ScrollSpec, col, text};
use serde_json::Value;
use ui_base::{App, type_};

/// The plan a held call carries. Read by the tool's name, not by its having a
/// `plan` field, which any other tool may take.
pub fn plan_asked<'a>(tool: &str, input: &'a Value) -> Option<&'a str> {
    if !matches!(tool, "exit_plan_mode" | "ExitPlanMode") {
        return None;
    }
    input.get("plan")?.as_str().filter(|p| !p.trim().is_empty())
}

/// The Plan tab.
pub fn body(app: &App, session: &str, plan: Option<&String>) -> El {
    let look = app.look();
    let Some(plan) = plan else {
        let note = text("No plan yet.").font(type_::UI).color(look.c.muted_foreground);
        return col().w_full().grow(1.0).min_h(0.0).center().padding(16.0).child(note);
    };
    let words = ui_markdown::Markdown::new(format!("plan/{session}"), plan.as_str()).render(app);
    col()
        .key("plan-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(col().w_full().px(16.0).pt(12.0).pb(16.0).child(words))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_the_plan_off_either_harnesss_tool_name() {
        let input = json!({ "plan": "## Step one" });
        assert_eq!(plan_asked("exit_plan_mode", &input), Some("## Step one"));
        assert_eq!(plan_asked("ExitPlanMode", &input), Some("## Step one"));
    }

    #[test]
    fn a_tool_that_merely_carries_a_plan_field_is_none() {
        assert_eq!(plan_asked("Bash", &json!({ "plan": "## Step one" })), None);
        assert_eq!(plan_asked("exit_plan_mode", &json!({ "plan": "  " })), None);
        assert_eq!(plan_asked("exit_plan_mode", &json!({})), None);
    }
}

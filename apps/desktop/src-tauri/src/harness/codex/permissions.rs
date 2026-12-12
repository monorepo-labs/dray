//! Codex's approval requests onto Dray's permission card.
//!
//! The same bargain [`claude_code::permissions`](crate::harness::claude_code::permissions)
//! makes, and for the same reason: **the options are the server's, not ours**.
//! Codex names what it will accept in `availableDecisions`, and each button
//! carries that value back untouched — so a decision Dray never has to compose
//! is one it can never compose wrongly.
//!
//! What differs is the reply. Claude answers a `control_request` with a
//! double-wrapped verdict; Codex answers a JSON-RPC request against the id it
//! asked on, and each button carries that whole result: `{"decision": …}` for
//! a command or file change, an elicitation result for an MCP tool call.

use crate::events::{PermissionBehavior, PermissionOption, PermissionOptionKind};
use crate::harness::claude_code::permissions::{PendingRequest, Reply, ResolvedOption};
use serde_json::{json, Value};

use super::parser::ApprovalRequest;

/// Which of the two approval requests this is, which is all the card needs to
/// name the call in a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalKind {
    /// The tool name the transcript already drew this call under, so the card
    /// and the row agree about what is being asked for.
    pub tool_name: &'static str,
    pub display_name: &'static str,
}

impl ApprovalKind {
    pub const COMMAND: Self = Self { tool_name: "shell", display_name: "Shell" };
    pub const FILE_CHANGE: Self = Self { tool_name: "apply_patch", display_name: "Edit" };
}

/// Builds the held request and the buttons for it in one pass, so what the user
/// is offered and what can be sent back cannot drift apart.
pub fn pending_for(
    request: &ApprovalRequest,
    kind: ApprovalKind,
    rpc_id: i64,
) -> (PendingRequest, Vec<PermissionOption>) {
    let resolved = build_options(request);
    let offered = resolved.iter().map(|r| r.option.clone()).collect();

    let options = resolved
        .into_iter()
        .map(|r| (r.option.id.clone(), r))
        .collect();

    let pending = PendingRequest {
        tool_use_id: request.item_id.clone(),
        tool_name: kind.tool_name.to_string(),
        // Codex rebuilds nothing from what we send back — the answer is the
        // decision alone — so there is no input to echo.
        input: Value::Null,
        options,
        reply: Reply::Rpc(rpc_id),
    };

    (pending, offered)
}

/// One button per decision the server offered, in the order the card reads:
/// allow first, standing grants in the middle, refusal last.
///
/// A decision this build cannot put into words is **dropped** rather than drawn
/// generically — the rule the Claude side already follows, and the reason the
/// wire value is carried rather than reconstructed.
fn build_options(request: &ApprovalRequest) -> Vec<ResolvedOption> {
    let mut options: Vec<ResolvedOption> = Vec::new();

    for decision in &request.available_decisions {
        let Some((label, kind, behavior)) = describe(decision, request) else {
            continue;
        };

        options.push(ResolvedOption {
            option: PermissionOption {
                id: format!("codex-{}", options.len()),
                label,
                kind,
                behavior,
            },
            updates: Vec::new(),
            decision: Some(json!({ "decision": decision })),
        });
    }

    options.sort_by_key(|o| order(o.option.kind));

    // A card with no way to say no cannot be answered honestly, and the server
    // has offered lists without one. `decline` is in both decision enums, so it
    // is always a legal answer even where it was not named.
    if !options
        .iter()
        .any(|o| o.option.behavior == PermissionBehavior::Deny)
    {
        options.push(ResolvedOption {
            option: PermissionOption {
                id: format!("codex-{}", options.len()),
                label: "Deny".to_string(),
                kind: PermissionOptionKind::Deny,
                behavior: PermissionBehavior::Deny,
            },
            updates: Vec::new(),
            decision: Some(json!({ "decision": "decline" })),
        });
    }

    options
}

/// What a decision does, said plainly enough to put on a button.
fn describe(
    decision: &Value,
    request: &ApprovalRequest,
) -> Option<(String, PermissionOptionKind, PermissionBehavior)> {
    use PermissionBehavior::{Allow, Deny};
    use PermissionOptionKind as Kind;

    if let Some(name) = decision.as_str() {
        return match name {
            "accept" => Some(("Allow once".to_string(), Kind::Once, Allow)),
            "acceptForSession" => Some((
                "Allow for this session".to_string(),
                Kind::AlwaysRule,
                Allow,
            )),
            // Two refusals, and the difference is worth a reader's attention:
            // one answers the model, the other ends the turn.
            "decline" => Some(("Deny".to_string(), Kind::Deny, Deny)),
            "cancel" => Some(("Stop the turn".to_string(), Kind::Deny, Deny)),
            _ => None,
        };
    }

    // The object forms carry the rule they would establish, which is what makes
    // them statable at all.
    let (name, body) = decision.as_object()?.iter().next()?;
    match name.as_str() {
        "acceptWithExecpolicyAmendment" => {
            // The whole command, not the amendment's argv: the reader is
            // agreeing to what they can see on the row above.
            let what = request.command.as_deref().unwrap_or("this command");
            Some((
                format!("Always allow {}", first_line(what)),
                Kind::AlwaysRule,
                Allow,
            ))
        }
        "applyNetworkPolicyAmendment" => {
            let host = body
                .get("network_policy_amendment")
                .and_then(|a| a.get("host"))
                .and_then(Value::as_str)?;
            Some((format!("Always allow {host}"), Kind::AlwaysRule, Allow))
        }
        _ => None,
    }
}

/// Allow first, standing grants next, refusal last — the order every permission
/// card in this app reads in.
fn order(kind: PermissionOptionKind) -> u8 {
    match kind {
        PermissionOptionKind::Once => 0,
        PermissionOptionKind::AlwaysRule
        | PermissionOptionKind::AlwaysDirectory
        | PermissionOptionKind::SwitchMode => 1,
        PermissionOptionKind::Deny => 2,
    }
}

/// A label is one line. A shell command is often several, and the rest of it is
/// on the row above anyway.
fn first_line(command: &str) -> String {
    let line = command.lines().next().unwrap_or(command).trim();
    if line.chars().count() > 40 {
        let cut: String = line.chars().take(39).collect();
        format!("{cut}…")
    } else {
        line.to_string()
    }
}

/// An MCP tool call Codex wants approved. Codex asks it as an
/// `mcpServer/elicitation/request` rather than an approval request
/// (`tool_call_mcp_elicitation`, stable and on by default), so the one thing
/// telling it apart from an MCP server's own form is `_meta`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct McpToolApproval {
    /// The connector's name where there is one, else the MCP server's.
    pub server: String,
    pub tool: String,
    /// Codex's own sentence, "Allow the github MCP server to run tool …?".
    pub message: String,
    pub arguments: Value,
    /// The standing grants offered: `session`, `always`, both or neither.
    pub persist: Vec<String>,
}

impl McpToolApproval {
    /// `None` for any elicitation that is not a tool approval — an MCP server's
    /// own form, a sign-in link, a verification — none of which has a card.
    pub fn read(params: &Value) -> Option<Self> {
        if params.get("mode")?.as_str()? != "form" {
            return None;
        }
        let meta = params.get("_meta")?;
        if meta.get("codex_approval_kind")?.as_str()? != "mcp_tool_call" {
            return None;
        }

        let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_string);
        let persist = match meta.get("persist") {
            Some(Value::String(one)) => vec![one.clone()],
            Some(Value::Array(many)) => many.iter().filter_map(|v| text(Some(v))).collect(),
            _ => Vec::new(),
        };

        Some(Self {
            server: text(meta.get("connector_name"))
                .or_else(|| text(params.get("serverName")))
                .unwrap_or_default(),
            tool: text(meta.get("tool_title"))
                .or_else(|| text(meta.get("tool_name")))
                .unwrap_or_default(),
            message: text(params.get("message")).unwrap_or_default(),
            arguments: meta.get("tool_params").cloned().unwrap_or(Value::Null),
            persist,
        })
    }
}

/// An elicitation result. A grant rides `_meta.persist`; an accept with no
/// content is "allow once", which is how Codex reads it.
fn elicitation_answer(action: &str, persist: Option<&str>) -> Value {
    json!({
        "action": action,
        "content": null,
        "_meta": persist.map(|p| json!({ "persist": p })),
    })
}

/// The answer to an elicitation Dray cannot draw. Shaped, where a JSON-RPC
/// error would be read as the same decline with an error in Codex's log.
pub fn elicitation_decline() -> Value {
    elicitation_answer("decline", None)
}

/// The card for an MCP tool approval: allow once, each grant Codex offered,
/// deny. `call_id` stands in for the tool call's id, which the request lacks.
pub fn pending_for_mcp(
    approval: &McpToolApproval,
    rpc_id: i64,
    call_id: &str,
) -> (PendingRequest, Vec<PermissionOption>) {
    use PermissionBehavior::{Allow, Deny};
    use PermissionOptionKind as Kind;

    let mut choices = vec![("Allow once".to_string(), Kind::Once, Allow, elicitation_answer("accept", None))];
    for grant in &approval.persist {
        let label = match grant.as_str() {
            "session" => "Allow for this session".to_string(),
            "always" if approval.tool.is_empty() => "Always allow".to_string(),
            "always" => format!("Always allow {}", approval.tool),
            _ => continue,
        };
        choices.push((label, Kind::AlwaysRule, Allow, elicitation_answer("accept", Some(grant))));
    }
    choices.push(("Deny".to_string(), Kind::Deny, Deny, elicitation_decline()));

    let resolved: Vec<ResolvedOption> = choices
        .into_iter()
        .enumerate()
        .map(|(i, (label, kind, behavior, answer))| ResolvedOption {
            option: PermissionOption { id: format!("codex-{i}"), label, kind, behavior },
            updates: Vec::new(),
            decision: Some(answer),
        })
        .collect();
    let offered = resolved.iter().map(|r| r.option.clone()).collect();

    let pending = PendingRequest {
        tool_use_id: call_id.to_string(),
        tool_name: approval.tool.clone(),
        input: Value::Null,
        options: resolved.into_iter().map(|r| (r.option.id.clone(), r)).collect(),
        reply: Reply::Rpc(rpc_id),
    };

    (pending, offered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request_offering(decisions: Value) -> ApprovalRequest {
        ApprovalRequest {
            item_id: "exec-1".to_string(),
            command: Some("printf 'hello' > notes.txt".to_string()),
            available_decisions: decisions.as_array().unwrap().clone(),
            ..Default::default()
        }
    }

    /// The real capture, which is the case worth pinning: this request offered
    /// no `decline` at all, so a card built only from what was named would have
    /// had no way to refuse.
    #[test]
    fn the_captured_request_gets_a_refusal_it_was_not_offered() {
        let request = request_offering(json!([
            "accept",
            {"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["/bin/zsh", "-lc", "printf"]}},
            "cancel"
        ]));

        let (pending, offered) = pending_for(&request, ApprovalKind::COMMAND, 7);

        let labels: Vec<&str> = offered.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Allow once",
                "Always allow printf 'hello' > notes.txt",
                "Stop the turn",
            ]
        );
        assert!(offered
            .iter()
            .any(|o| o.behavior == PermissionBehavior::Deny));
        assert_eq!(pending.reply, Reply::Rpc(7));
        assert_eq!(pending.tool_use_id, "exec-1");
    }

    /// The value goes back exactly as it arrived. Retyping an amendment is the
    /// one way this could grant something the server never offered.
    #[test]
    fn a_button_carries_the_servers_own_decision() {
        let amendment = json!({"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["/bin/zsh"]}});
        let request = request_offering(json!(["accept", amendment.clone(), "decline"]));

        let (pending, offered) = pending_for(&request, ApprovalKind::COMMAND, 1);
        let always = offered
            .iter()
            .find(|o| o.kind == PermissionOptionKind::AlwaysRule)
            .expect("the amendment is offered");

        assert_eq!(
            pending.options[&always.id].decision.as_ref().unwrap(),
            &json!({ "decision": amendment })
        );
    }

    /// A decision whose effect cannot be stated is dropped, not drawn as a
    /// button nobody can predict.
    #[test]
    fn an_unstatable_decision_is_dropped() {
        let request = request_offering(json!([
            "accept",
            {"somethingNewEntirely": {}},
            {"applyNetworkPolicyAmendment": {"network_policy_amendment": {"host": "example.com", "action": "allow"}}},
            "decline"
        ]));

        let (_, offered) = pending_for(&request, ApprovalKind::COMMAND, 1);
        let labels: Vec<&str> = offered.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Allow once", "Always allow example.com", "Deny"]
        );
    }

    /// `persist` arrives as one string where Codex offers a single grant, and
    /// a tool allowed no standing grant offers only once or deny. A connector
    /// is named over the `codex_apps` server it runs through.
    #[test]
    fn an_mcp_card_offers_only_the_grants_codex_named() {
        let read = |persist: Value| {
            McpToolApproval::read(&json!({
                "mode": "form",
                "serverName": "codex_apps",
                "message": "Allow Gmail to run tool \"send\"?",
                "_meta": {"codex_approval_kind": "mcp_tool_call", "persist": persist,
                          "tool_name": "send", "connector_name": "Gmail"},
            }))
            .unwrap()
        };
        let labels = |approval: &McpToolApproval| -> Vec<String> {
            pending_for_mcp(approval, 1, "r").1.into_iter().map(|o| o.label).collect()
        };

        let one = read(json!("session"));
        assert_eq!(one.server, "Gmail");
        assert_eq!(labels(&one), ["Allow once", "Allow for this session", "Deny"]);
        assert_eq!(labels(&read(Value::Null)), ["Allow once", "Deny"]);

        let (pending, offered) = pending_for_mcp(&one, 1, "r");
        assert_eq!(
            pending.options[&offered[0].id].decision,
            Some(json!({"action": "accept", "content": null, "_meta": null}))
        );
    }

    /// A file change carries no command, so the amendment label has nothing to
    /// name — and the request kind is what the card says instead.
    #[test]
    fn a_file_change_names_its_own_tool() {
        let request = ApprovalRequest {
            item_id: "patch-1".to_string(),
            available_decisions: vec![json!("accept"), json!("decline")],
            ..Default::default()
        };

        let (pending, _) = pending_for(&request, ApprovalKind::FILE_CHANGE, 2);
        assert_eq!(pending.tool_name, "apply_patch");
    }
}

//! The answer side of a permission request.
//!
//! A `can_use_tool` control request blocks the CLI until a `control_response`
//! carrying its `request_id` comes back, so this module exists to make sure one
//! always does. It turns the CLI's own suggestions into the buttons a user sees,
//! remembers which button carried which rule, and builds the reply.
//!
//! The rules never leave Rust. An option travels to the frontend as an id and a
//! label; the frontend answers with the id. That way a standing rule — the one
//! thing here that outlives the call it was granted for — is only ever composed
//! from what the CLI proposed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::parser::{ElicitationRequest, PermissionRequest, PermissionUpdate};
use crate::events::{AgentEventPayload, PermissionBehavior, PermissionOption, PermissionOptionKind};

/// Shared between the stdout task, which registers requests, and [`Session`],
/// which answers them.
///
/// A blocking `Mutex` rather than tokio's: the mapper registers entries from
/// inside a synchronous `map`, and every critical section here is a hash lookup
/// with no await in it.
///
/// (crate::session::Session)
pub type PendingPermissions = Arc<Mutex<HashMap<String, PendingRequest>>>;

/// One unanswered request, held from the moment it is parsed until a reply goes
/// out. Dropping an entry without replying leaves the CLI waiting.
#[derive(Debug, Clone)]
pub struct PendingRequest {
    pub tool_use_id: String,
    pub tool_name: String,
    /// The call's arguments, echoed back on an allow. Never edited — a host may
    /// rewrite them here, and nothing in this app does. `Null` for a harness
    /// that rebuilds nothing from the answer, which Codex does not.
    pub input: Value,
    /// Keyed by [`PermissionOption::id`].
    pub options: HashMap<String, ResolvedOption>,
    /// Which channel the answer travels on, and so what shape it takes. Held
    /// here rather than worked out at reply time because only the reader that
    /// took the request knows — and an answer aimed at the wrong id is ignored
    /// in silence on every protocol.
    pub reply: Reply,
}

/// How a request is answered: one shape per harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Claude Code: a `control_response` addressed by the request id the entry
    /// is filed under.
    Control,
    /// Codex asked as a JSON-RPC peer, so the answer names the id it asked with.
    Rpc(i64),
    /// A pi *extension* dialog (`select`, `confirm`, `input`), answered in its
    /// method's own shape: pi has no one verdict envelope, and `confirm` reads
    /// a different field from the other two. A pi permission gate — should one
    /// ever exist — would take this too, since what varies is the reply shape
    /// and not who asked.
    PiDialog(String),
}

impl PendingRequest {
    /// Takes this card down without the reader answering it: the agent has
    /// stopped waiting, or is gone.
    pub fn withdrawn(self, request_id: String) -> AgentEventPayload {
        AgentEventPayload::PermissionDecided {
            request_id,
            tool_use_id: self.tool_use_id,
            behavior: PermissionBehavior::Deny,
            label: "Withdrawn".to_string(),
            automatic: true,
        }
    }
}

/// Takes down every card still up, for a child that is gone.
pub fn withdraw_all(pending: &PendingPermissions) -> Vec<AgentEventPayload> {
    let cards = std::mem::take(&mut *pending.lock().expect("pending permissions mutex poisoned"));
    cards.into_iter().map(|(id, card)| card.withdrawn(id)).collect()
}

/// The id a JSON-RPC peer's request is filed and drawn under, which is never
/// the RPC id itself. That one counts from 0 in each child process, so after a
/// respawn the new child's first ask repeated an id the transcript already held
/// a decision for, and its card never drew (#301). The RPC id rides
/// [`Reply::Rpc`], which is all the answer needs.
pub fn rpc_request_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

impl Reply {
    /// The dialog method, for a request that came from a pi dialog.
    pub fn dialog_method(&self) -> Option<&str> {
        match self {
            Reply::PiDialog(method) => Some(method),
            _ => None,
        }
    }
}

/// A button, plus the wire payload picking it sends.
///
/// The two payload fields are one per harness and exactly one is ever set:
/// Claude composes a verdict out of `updates` at reply time, where Codex was
/// handed its answer by the server and carries it back whole. A Claude
/// elicitation carries its whole result too.
#[derive(Debug, Clone)]
pub struct ResolvedOption {
    pub option: PermissionOption,
    pub updates: Vec<PermissionUpdate>,
    /// This button's whole result, sent as built.
    pub decision: Option<Value>,
}

impl PendingRequest {
    /// Builds the entry and the option list in one pass, so what the user is
    /// offered and what the app can honour cannot drift apart.
    pub fn new(request: &PermissionRequest) -> (Self, Vec<PermissionOption>) {
        let resolved = build_options(request);
        let offered = resolved.iter().map(|r| r.option.clone()).collect();

        let options = resolved
            .into_iter()
            .map(|r| (r.option.id.clone(), r))
            .collect();

        let pending = Self {
            tool_use_id: request.tool_use_id.clone(),
            tool_name: request.tool_name.clone(),
            input: request.input.clone(),
            options,
            reply: Reply::Control,
        };

        (pending, offered)
    }

    /// A request answered by a filled-in form rather than a button, so it holds
    /// no options: nothing the frontend can send resolves to a rule, and the
    /// standing-rule suggestions the CLI attaches would grant a *tool* the user
    /// was never asked about.
    pub fn for_questions(request: &PermissionRequest) -> Self {
        Self {
            options: HashMap::new(),
            ..Self::new(request).0
        }
    }
}

/// Allow-once first, deny last, and whatever standing rules this particular call
/// could establish in between.
///
/// A suggestion is only rendered when its effect can be stated in the label. The
/// CLI's set is open-ended and a button whose consequence the user can't read is
/// worse than one button fewer, so unmapped kinds — the `remove*` and `replace*`
/// families, none of which a permission prompt has been seen to suggest — are
/// dropped rather than shown generically.
fn build_options(request: &PermissionRequest) -> Vec<ResolvedOption> {
    let mut options = vec![ResolvedOption {
        option: PermissionOption {
            id: "once".to_string(),
            label: "Allow once".to_string(),
            kind: PermissionOptionKind::Once,
            behavior: PermissionBehavior::Allow,
        },
        updates: Vec::new(),
        decision: None,
    }];

    for (index, suggestion) in request.permission_suggestions.iter().enumerate() {
        let (label, kind, behavior) = match suggestion {
            // Suppressed when the rule would be broader than the ask: the CLI
            // sets this where the rule it can compose covers the whole tool but
            // the question was about one verb, so "always allow" would grant
            // more than it says.
            PermissionUpdate::AddRules {
                rules, behavior, ..
            } if !request.suppress_always_allow_rule => {
                if rules.is_empty() {
                    continue;
                }
                // Every rule, not the first. The button applies the whole
                // suggestion, and a compound command carries one rule per
                // part: `git add . && git commit` read "Always allow git
                // add:*" and granted `git commit:*` with it.
                let subject = rules
                    .iter()
                    .map(|rule| {
                        rule.rule_content
                            .clone()
                            .unwrap_or_else(|| format!("all {} calls", rule.tool_name))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");

                let allow = behavior == "allow";
                (
                    format!("{} {subject}", if allow { "Always allow" } else { "Always deny" }),
                    PermissionOptionKind::AlwaysRule,
                    if allow {
                        PermissionBehavior::Allow
                    } else {
                        PermissionBehavior::Deny
                    },
                )
            }

            PermissionUpdate::AddDirectories { directories, .. } => {
                if directories.is_empty() {
                    continue;
                }
                // All of them, for the rules' reason above.
                let dir = directories.join(", ");
                (
                    format!("Always allow in {dir}"),
                    PermissionOptionKind::AlwaysDirectory,
                    PermissionBehavior::Allow,
                )
            }

            PermissionUpdate::SetMode { mode, .. } => (
                mode_label(mode),
                PermissionOptionKind::SwitchMode,
                PermissionBehavior::Allow,
            ),

            _ => continue,
        };

        options.push(ResolvedOption {
            option: PermissionOption {
                // Positional rather than derived from the rule: two suggestions
                // can propose the same rule at different destinations, and the
                // id only has to be unique within this request.
                id: format!("suggestion_{index}"),
                label,
                kind,
                behavior,
            },
            updates: vec![suggestion.clone()],
            decision: None,
        });
    }

    options.push(ResolvedOption {
        option: PermissionOption {
            id: "deny".to_string(),
            label: "Deny".to_string(),
            kind: PermissionOptionKind::Deny,
            behavior: PermissionBehavior::Deny,
        },
        updates: Vec::new(),
        decision: None,
    });

    options
}

/// Named where the mode is one this app offers, and described generically
/// otherwise — the CLI's mode set is wider than [`ApprovalPolicy`] and grows.
///
/// (crate::events::ApprovalPolicy)
fn mode_label(mode: &str) -> String {
    match mode {
        "acceptEdits" => "Accept all edits this session".to_string(),
        "bypassPermissions" => "Stop asking this session".to_string(),
        "plan" => "Switch to plan mode".to_string(),
        "dontAsk" => "Don't ask again this session".to_string(),
        other => format!("Switch to {other} mode"),
    }
}

/// The reply the CLI is waiting on.
///
/// The envelope double-wraps `response` — the outer one is the control-protocol
/// verdict, the inner the permission decision — and the CLI ignores a reply
/// shaped any other way, silently, until its own deadline denies the call.
pub fn decision_response(
    request_id: &str,
    pending: &PendingRequest,
    chosen: &ResolvedOption,
) -> Value {
    // An elicitation's button carries its whole result, which no verdict
    // field belongs in.
    if let Some(result) = &chosen.decision {
        return control_success(request_id, result.clone());
    }

    let mut decision = match chosen.option.behavior {
        PermissionBehavior::Allow => json!({
            "behavior": "allow",
            "updatedInput": pending.input,
        }),
        PermissionBehavior::Deny => json!({
            "behavior": "deny",
            "message": format!("The user denied permission to use {}.", pending.tool_name),
        }),
    };

    decision["toolUseID"] = json!(pending.tool_use_id);
    if !chosen.updates.is_empty() {
        decision["updatedPermissions"] = json!(chosen.updates);
    }

    control_success(request_id, decision)
}

fn control_success(request_id: &str, response: Value) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": response,
        },
    })
}

/// Why an elicitation gets no card, or `None` where it does. Only one with
/// nothing to fill in is drawn — a confirmation, the shape an MCP server's
/// permission prompt takes — on the permission card, as Codex's MCP tool
/// approvals are (#2083). A form with fields or a sign-in link has no card.
pub fn elicitation_unanswerable(request: &ElicitationRequest) -> Option<String> {
    match request.mode.as_deref() {
        None | Some("form") => {}
        Some(mode) => return Some(format!("no card for elicitation mode {mode}")),
    }
    let fields = request
        .requested_schema
        .as_ref()
        .and_then(|schema| schema.get("properties"))
        .and_then(Value::as_object)
        .is_some_and(|properties| !properties.is_empty());
    fields.then(|| "no card for a form with fields".to_string())
}

/// The card for a confirmation an MCP server asked for: Accept or Decline.
/// The request names no tool call, so `request_id` stands in for one.
pub fn pending_for_elicitation(
    request_id: &str,
    request: &ElicitationRequest,
) -> (PendingRequest, Vec<PermissionOption>) {
    let choices = [
        ("accept", "Accept", PermissionOptionKind::Once, PermissionBehavior::Allow),
        ("decline", "Decline", PermissionOptionKind::Deny, PermissionBehavior::Deny),
    ];
    let resolved: Vec<ResolvedOption> = choices
        .into_iter()
        .map(|(action, label, kind, behavior)| ResolvedOption {
            option: PermissionOption { id: action.to_string(), label: label.to_string(), kind, behavior },
            updates: Vec::new(),
            decision: Some(elicitation_result(action)),
        })
        .collect();
    let offered = resolved.iter().map(|r| r.option.clone()).collect();

    let pending = PendingRequest {
        tool_use_id: request_id.to_string(),
        tool_name: request.mcp_server_name.clone(),
        input: Value::Null,
        options: resolved.into_iter().map(|r| (r.option.id.clone(), r)).collect(),
        reply: Reply::Control,
    };

    (pending, offered)
}

/// An accept carries empty `content`, which is what a form asking for nothing
/// answers in MCP; a decline carries none.
fn elicitation_result(action: &str) -> Value {
    match action {
        "accept" => json!({ "action": "accept", "content": {} }),
        _ => json!({ "action": action }),
    }
}

/// Refuses a control request in its own subtype's shape: an elicitation is
/// declined, anything else denied with `reason`. A permission verdict sent to
/// an elicitation is not an answer the CLI can read.
pub fn refusal(request_id: &str, subtype: &str, reason: &str) -> Value {
    match subtype {
        "elicitation" => control_success(request_id, elicitation_result("decline")),
        _ => auto_deny_response(request_id, reason),
    }
}

/// The reply to an `AskUserQuestion`, whose verdict is always *allow*: the call
/// is never in question, only what it should return.
///
/// The answers ride inside the tool's own input, keyed by each question's
/// verbatim text — the harness matches on the string, so a key it doesn't
/// recognize is silently no answer at all. Everything else about the input is
/// echoed back untouched, since the harness reads its own `questions` array out
/// of the same object to build the tool result.
///
/// An unanswered question is simply absent. That is what makes skipping a real
/// answer rather than a refusal: the harness honours a partial map, and reports
/// "the user did not answer" only for an empty one.
pub fn answer_response(
    request_id: &str,
    pending: &PendingRequest,
    answers: &HashMap<String, String>,
) -> Value {
    let mut input = pending.input.clone();
    // Only reachable for input that parsed as questions, so it is an object —
    // but a non-object still has to produce a reply rather than none.
    if let Some(object) = input.as_object_mut() {
        object.insert("answers".to_string(), json!(answers));
    }

    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": {
                "behavior": "allow",
                "updatedInput": input,
                "toolUseID": pending.tool_use_id,
            },
        },
    })
}

/// Refuses a request this build can't put to the user. Sent for a control
/// request subtype we don't model: the CLI blocks until answered, so staying
/// silent would hang the turn on a line we already know we can't act on.
pub fn auto_deny_response(request_id: &str, reason: &str) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": {"behavior": "deny", "message": reason},
        },
    })
}

/// The id of a control request this build could not parse, so it can still
/// be refused.
///
/// The reply guarantee rests on the request parsing, and a `can_use_tool`
/// carrying a suggestion type this build cannot spell fails the whole line —
/// leaving the CLI blocked on an id nothing was going to answer. Read loosely
/// here, off the one field a refusal needs.
pub fn unparsed_request_id(line: &str) -> Option<String> {
    let value: Value = serde_json::from_str(line).ok()?;
    if value.get("type")?.as_str()? != "control_request" {
        return None;
    }
    value.get("request_id")?.as_str().map(str::to_string)
}

/// A control request's `subtype`, read loosely for the same reason as
/// [`unparsed_request_id`]: it names a refused request on its failure report,
/// and the request is refused because it did not parse.
pub fn request_subtype(line: &str) -> String {
    serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|value| value.get("request")?.get("subtype")?.as_str().map(str::to_string))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::claude_code::parser::PermissionRule;

    /// A request that fails to parse is the hung turn the read loop exists to
    /// prevent: its id must still come out, and nothing else may look like one.
    #[test]
    fn an_unparsed_control_request_still_gives_up_its_id() {
        use crate::harness::claude_code::parser::parse_line;

        let line = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{},"tool_use_id":"t","permission_suggestions":[{"type":"from_the_future"}]}}"#;
        assert!(parse_line(line).is_err(), "the capture this pins now parses");
        assert_eq!(unparsed_request_id(line).as_deref(), Some("r1"));

        assert_eq!(unparsed_request_id(r#"{"type":"assistant","request_id":"r1"}"#), None);
        assert_eq!(unparsed_request_id(r#"{"type":"control_request"}"#), None);
        assert_eq!(unparsed_request_id("not json"), None);
        assert_eq!(request_subtype(line), "can_use_tool");
    }

    /// The subtype is what a refused request's report names, so one Dray has no
    /// variant for must still give it up.
    #[test]
    fn an_unmodelled_request_names_its_subtype() {
        let line = r#"{"type":"control_request","request_id":"r2","request":{"subtype":"from_the_future","x":1}}"#;
        assert_eq!(request_subtype(line), "from_the_future");
        assert_eq!(request_subtype("not json"), "");
    }

    fn request_with(suggestions: Vec<PermissionUpdate>) -> PermissionRequest {
        PermissionRequest {
            tool_name: "Bash".to_string(),
            input: json!({"command": "touch ./marker.txt"}),
            tool_use_id: "toolu_1".to_string(),
            permission_suggestions: suggestions,
            blocked_path: None,
            decision_reason: None,
            decision_reason_type: None,
            suppress_always_allow_rule: false,
            requires_user_interaction: false,
            title: None,
            display_name: None,
            description: None,
            agent_id: None,
        }
    }

    #[test]
    fn always_offers_once_and_deny_around_the_suggestions() {
        let (_, options) = PendingRequest::new(&request_with(Vec::new()));

        assert_eq!(options.len(), 2);
        assert_eq!(options[0].kind, PermissionOptionKind::Once);
        assert_eq!(options[1].kind, PermissionOptionKind::Deny);
    }

    /// The exact suggestion set a `touch` under `manual` produced, so the labels
    /// are pinned against real CLI output rather than an invented shape.
    #[test]
    fn builds_a_button_per_supported_suggestion() {
        let (_, options) = PendingRequest::new(&request_with(vec![
            PermissionUpdate::AddRules {
                rules: vec![PermissionRule {
                    tool_name: "Bash".to_string(),
                    rule_content: Some("touch ./marker.txt".to_string()),
                }],
                behavior: "allow".to_string(),
                destination: "localSettings".to_string(),
            },
            PermissionUpdate::AddDirectories {
                directories: vec!["/tmp/proj".to_string()],
                destination: "session".to_string(),
            },
            PermissionUpdate::SetMode {
                mode: "acceptEdits".to_string(),
                destination: "session".to_string(),
            },
        ]));

        let labels: Vec<_> = options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Allow once",
                "Always allow touch ./marker.txt",
                "Always allow in /tmp/proj",
                "Accept all edits this session",
                "Deny",
            ]
        );
    }

    /// One suggestion can carry several rules and the button applies them all,
    /// so the label has to name them all: a grant the reader cannot read off
    /// the button is one they never gave.
    #[test]
    fn a_standing_rule_names_everything_it_grants() {
        let rule = |content: Option<&str>| PermissionRule {
            tool_name: "Bash".to_string(),
            rule_content: content.map(str::to_string),
        };
        let (_, options) = PendingRequest::new(&request_with(vec![
            PermissionUpdate::AddRules {
                rules: vec![rule(Some("git add:*")), rule(Some("git commit:*")), rule(None)],
                behavior: "allow".to_string(),
                destination: "localSettings".to_string(),
            },
            PermissionUpdate::AddDirectories {
                directories: vec!["/tmp/a".to_string(), "/tmp/b".to_string()],
                destination: "session".to_string(),
            },
        ]));

        let labels: Vec<_> = options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Allow once",
                "Always allow git add:*, git commit:*, all Bash calls",
                "Always allow in /tmp/a, /tmp/b",
                "Deny",
            ]
        );
    }

    /// The flag exists precisely because the composable rule is broader than the
    /// question, so the rule button has to go while the rest stay.
    #[test]
    fn suppresses_the_always_allow_rule_when_the_cli_asks_it_to() {
        let mut request = request_with(vec![
            PermissionUpdate::AddRules {
                rules: vec![PermissionRule {
                    tool_name: "Bash".to_string(),
                    rule_content: Some("rm -rf /".to_string()),
                }],
                behavior: "allow".to_string(),
                destination: "localSettings".to_string(),
            },
            PermissionUpdate::SetMode {
                mode: "acceptEdits".to_string(),
                destination: "session".to_string(),
            },
        ]);
        request.suppress_always_allow_rule = true;

        let (_, options) = PendingRequest::new(&request);

        assert!(!options
            .iter()
            .any(|o| o.kind == PermissionOptionKind::AlwaysRule));
        assert!(options
            .iter()
            .any(|o| o.kind == PermissionOptionKind::SwitchMode));
    }

    /// Pins the double-wrapped envelope: the CLI ignores anything else without
    /// complaint, so a shape regression would present as a hung turn.
    #[test]
    fn allow_carries_the_input_back_and_the_rule_alongside() {
        let suggestion = PermissionUpdate::AddRules {
            rules: vec![PermissionRule {
                tool_name: "Bash".to_string(),
                rule_content: Some("touch ./marker.txt".to_string()),
            }],
            behavior: "allow".to_string(),
            destination: "localSettings".to_string(),
        };
        let (pending, _) = PendingRequest::new(&request_with(vec![suggestion]));
        let chosen = &pending.options["suggestion_0"];

        let response = decision_response("req_1", &pending, chosen);
        let inner = &response["response"]["response"];

        assert_eq!(response["type"], "control_response");
        assert_eq!(response["response"]["subtype"], "success");
        assert_eq!(response["response"]["request_id"], "req_1");
        assert_eq!(inner["behavior"], "allow");
        assert_eq!(inner["toolUseID"], "toolu_1");
        assert_eq!(inner["updatedInput"]["command"], "touch ./marker.txt");
        assert_eq!(inner["updatedPermissions"][0]["type"], "addRules");
        assert_eq!(
            inner["updatedPermissions"][0]["rules"][0]["toolName"],
            "Bash"
        );
    }

    /// Pins the two facts a working answer depends on, both verified against the
    /// CLI: the verdict is an allow, and the answers ride *inside* the tool's own
    /// input keyed by the question's verbatim text. Send them anywhere else and
    /// the call runs reporting that nobody answered.
    #[test]
    fn an_answer_rides_back_inside_the_tools_own_input() {
        let mut request = request_with(Vec::new());
        request.tool_name = "AskUserQuestion".to_string();
        request.input = json!({
            "questions": [{"question": "Tabs or spaces?", "header": "Indentation",
                           "options": [{"label": "Tabs"}, {"label": "Spaces"}],
                           "multiSelect": false}]
        });
        let pending = PendingRequest::for_questions(&request);

        let answers = HashMap::from([("Tabs or spaces?".to_string(), "Tabs".to_string())]);
        let inner = answer_response("req_1", &pending, &answers)["response"]["response"].clone();

        assert_eq!(inner["behavior"], "allow");
        assert_eq!(inner["toolUseID"], "toolu_1");
        assert_eq!(inner["updatedInput"]["answers"]["Tabs or spaces?"], "Tabs");
        // Echoed untouched: the harness rebuilds the tool result from this same
        // object, so a dropped `questions` array loses what was asked.
        assert_eq!(
            inner["updatedInput"]["questions"][0]["question"],
            "Tabs or spaces?"
        );
    }

    /// Skipping everything is still an allow. Denying instead would report a
    /// refused tool call, which is not what happened.
    #[test]
    fn skipping_every_question_still_allows_the_call() {
        let mut request = request_with(Vec::new());
        request.tool_name = "AskUserQuestion".to_string();
        request.input = json!({"questions": []});
        let pending = PendingRequest::for_questions(&request);

        let inner =
            answer_response("req_1", &pending, &HashMap::new())["response"]["response"].clone();

        assert_eq!(inner["behavior"], "allow");
        assert_eq!(inner["updatedInput"]["answers"], json!({}));
    }

    #[test]
    fn deny_sends_a_message_and_no_permission_updates() {
        let (pending, _) = PendingRequest::new(&request_with(Vec::new()));
        let chosen = &pending.options["deny"];

        let inner = decision_response("req_1", &pending, chosen)["response"]["response"].clone();

        assert_eq!(inner["behavior"], "deny");
        assert!(inner["message"].as_str().unwrap().contains("Bash"));
        assert!(inner.get("updatedPermissions").is_none());
    }

    fn elicitation(mode: Option<&str>, schema: Option<Value>) -> ElicitationRequest {
        ElicitationRequest {
            mcp_server_name: "deploys".to_string(),
            message: "Deploy build 812 to production?".to_string(),
            mode: mode.map(str::to_string),
            requested_schema: schema,
            ..Default::default()
        }
    }

    /// A confirmation is drawn whether its schema is absent, empty or has no
    /// properties; a form with a field or a sign-in link is not.
    #[test]
    fn only_an_elicitation_asking_for_nothing_draws_a_card() {
        assert_eq!(elicitation_unanswerable(&elicitation(None, None)), None);
        let empty = json!({"type": "object", "properties": {}});
        assert_eq!(elicitation_unanswerable(&elicitation(Some("form"), Some(empty))), None);
        assert_eq!(elicitation_unanswerable(&elicitation(None, Some(json!({"type": "object"})))), None);

        let form = json!({"type": "object", "properties": {"name": {"type": "string"}}});
        assert!(elicitation_unanswerable(&elicitation(Some("form"), Some(form))).is_some());
        assert!(elicitation_unanswerable(&elicitation(Some("url"), None)).is_some());
    }

    /// Each button sends an elicitation result, never a permission verdict:
    /// the CLI reads `action` and nothing else.
    #[test]
    fn an_elicitation_answer_is_an_elicitation_result() {
        let (pending, offered) = pending_for_elicitation("req_9", &elicitation(None, None));
        let labels: Vec<_> = offered.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, ["Accept", "Decline"]);
        assert_eq!(pending.reply, Reply::Control);

        let sent = |id: &str| decision_response("req_9", &pending, &pending.options[id]);
        assert_eq!(
            sent("accept"),
            json!({"type": "control_response", "response": {"subtype": "success", "request_id": "req_9",
                   "response": {"action": "accept", "content": {}}}})
        );
        assert_eq!(sent("decline")["response"]["response"], json!({"action": "decline"}));
    }

    /// A refused elicitation is declined in its own shape; any other subtype
    /// keeps the permission denial.
    #[test]
    fn a_refusal_takes_the_shape_of_what_it_refuses() {
        assert_eq!(refusal("r", "elicitation", "x")["response"]["response"], json!({"action": "decline"}));
        assert_eq!(refusal("r", "can_use_tool", "x")["response"]["response"]["behavior"], "deny");
    }
}

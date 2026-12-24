//! Calls that failed on a path that matters, by command and class and never by
//! what was said (`lib/scriptErrors.ts`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};
use ui_base::FailedCall;

use crate::Sent;

/// Calls whose failure is worth knowing about: a send, a bot, a project, the
/// cloud, a server, a sign-in, an upload. Polls and reads that fail quietly on
/// purpose stay out, or the report would be mostly noise.
const REPORTED: &[&str] = &[
    "send_msg",
    "fork_session",
    "start_pr_session",
    "switch_agent",
    "create_bot",
    "start_bot",
    "edit_bot",
    "send_issue_to_bot",
    "bot_task_reply",
    "add_project",
    "clone_github_repo",
    "merge_pr",
    "cloud_api",
    "cloud_info",
    "start_cloud_machine",
    "drop_cloud_machine",
    "save_cloud_transcript",
    "cloud_transcript",
    "resume_boat",
    "extend_boat",
    "add_server",
    "add_ssh_server",
    "install_on_server",
    "update_server",
    "account_sign_in_start",
    "org_link_start",
    "upload_attachment",
    "paste_attachments",
];

/// What `track_call_failed` takes for `call`, once a run for each command,
/// class and place it went. `path` still names an org and a project: it goes to
/// this machine's server alone, which cuts every name out before sending.
pub(crate) fn report(call: &FailedCall, sent: &mut Sent) -> Option<Value> {
    if !REPORTED.contains(&call.cmd) {
        return None;
    }
    let class = class(call.error)?;
    let cloud = |key: &str| (call.cmd == "cloud_api").then(|| call.args[key].as_str()).flatten();
    let report = json!({
        "command": call.cmd,
        "class": class,
        "remote": call.remote,
        "method": cloud("method"),
        "path": cloud("path"),
    });
    sent.first(report.to_string()).then_some(report)
}

fn pattern(words: &str) -> Regex {
    Regex::new(words).expect("a pattern of our own")
}

/// An error's closed class, or `None` for a call the reader took back.
fn class(error: &Value) -> Option<&'static str> {
    static STATUS: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"\banswered ([0-9])[0-9][0-9]\b|\bstatus (client|server) error\b"));
    static LATE: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)didn't answer in time|didn't come back in time|timed out|took too long"));
    static GONE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?i)lost the connection to|is not connected|connection closed before|no server named|couldn't reach|error sending request",
        )
    });
    // This app's own wire words both differently (`wire/src/live.rs`).
    static WIRE_LATE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^wss?://\S+ did not answer in time"));
    static WIRE_GONE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^(no Dray server is running on |could not reach wss?://|the server (closed the connection|stopped answering)$|IO error: |WebSocket protocol error: )",
        )
    });

    let Some(text) = error.as_str() else { return Some("ipc") };
    if text == "cancelled" {
        return None;
    }
    if text == "signed_out" {
        return Some("signed_out");
    }
    if text.starts_with("unknown command") {
        return Some("unknown_command");
    }
    if let Some(status) = STATUS.captures(text) {
        let is = |group, word| status.get(group).is_some_and(|m| m.as_str() == word);
        return Some(if is(1, "5") || is(2, "server") {
            "http_5xx"
        } else {
            "http_4xx"
        });
    }
    if LATE.is_match(text) || WIRE_LATE.is_match(text) {
        return Some("timeout");
    }
    if GONE.is_match(text) || WIRE_GONE.is_match(text) {
        return Some("unreachable");
    }
    Some("refused")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(cmd: &str, args: Value, remote: bool, error: &str, sent: &mut Sent) -> Option<Value> {
        let error = json!(error);
        report(
            &FailedCall {
                cmd,
                args: &args,
                remote,
                error: &error,
            },
            sent,
        )
    }

    #[test]
    fn classes_a_failure_without_keeping_it() {
        for (error, class) in [
            ("cancelled", None),
            ("signed_out", Some("signed_out")),
            ("unknown command send_msg", Some("unknown_command")),
            ("drayhq.com answered 503 Service Unavailable", Some("http_5xx")),
            ("the archive store answered 404 Not Found", Some("http_4xx")),
            ("HTTP status server error (502 Bad Gateway)", Some("http_5xx")),
            ("HTTP status client error (403 Forbidden)", Some("http_4xx")),
            ("drayhq.com didn't answer in time", Some("timeout")),
            ("Sam's Mac is not connected", Some("unreachable")),
            ("Couldn't reach drayhq.com", Some("unreachable")),
            ("lost the connection to Sam's Mac", Some("unreachable")),
            ("Sam's box didn't come back in time.", Some("timeout")),
            ("No such repo /Users/sam/acme", Some("refused")),
        ] {
            assert_eq!(super::class(&json!(error)), class, "{error}");
        }
        assert_eq!(class(&json!({ "message": "timed out", "code": "x" })), Some("ipc"));
    }

    #[test]
    fn knows_this_apps_own_wire_going_away() {
        for (error, class) in [
            ("no Dray server is running on /home/ada/.dray", "unreachable"),
            ("the server closed the connection", "unreachable"),
            ("the server stopped answering", "unreachable"),
            (
                "could not reach ws://127.0.0.1:7341: IO error: Connection refused (os error 111)",
                "unreachable",
            ),
            ("IO error: Connection reset by peer (os error 104)", "unreachable"),
            ("ws://127.0.0.1:7341 did not answer in time", "timeout"),
        ] {
            assert_eq!(super::class(&json!(error)), Some(class), "{error}");
        }
    }

    #[test]
    fn reports_an_important_command_once_per_class_and_never_its_arguments() {
        let mut sent = Sent::default();
        let args = json!({ "sessionId": "s", "prompt": "secret plans", "cwd": "/Users/sam/acme" });
        let mut send = |error| failed("send_msg", args.clone(), true, error, &mut sent);
        assert_eq!(
            send("Sam's Mac is not connected"),
            Some(
                json!({ "command": "send_msg", "class": "unreachable", "remote": true, "method": null, "path": null })
            )
        );
        assert_eq!(send("Sam's Mac is not connected"), None);
        assert!(send("timed out").is_some());
    }

    #[test]
    fn passes_a_cloud_calls_path_on_for_the_server_to_cut() {
        let args = json!({ "method": "POST", "path": "orgs/acme/projects/web/build", "body": { "env": [] } });
        assert_eq!(
            failed(
                "cloud_api",
                args,
                false,
                "drayhq.com answered 500",
                &mut Sent::default()
            ),
            Some(
                json!({ "command": "cloud_api", "class": "http_5xx", "remote": false, "method": "POST", "path": "orgs/acme/projects/web/build" })
            )
        );
    }

    #[test]
    fn leaves_a_command_off_the_list_alone() {
        assert_eq!(
            failed("pr_marks", json!({}), false, "rate limited", &mut Sent::default()),
            None
        );
    }
}

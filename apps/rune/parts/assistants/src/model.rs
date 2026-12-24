//! What drayhq.com says of the assistants on an account (`lib/assistants.ts`).

use serde::{Deserialize, Serialize};
use ui_base::store::time::relative;

/// Remote MCP's UI. `dray_proto::REMOTE_MCP` is the server's half; flip both together.
pub const REMOTE_MCP: bool = true;

/// Which servers an assistant reaches: any the account may use, now and later,
/// or the ids ticked.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(from = "Wire", into = "Wire")]
pub enum Reach {
    Any,
    Only(Vec<String>),
}

/// `"any"`, or the ids.
#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
enum Wire {
    Word(String),
    Ids(Vec<String>),
}

impl From<Wire> for Reach {
    fn from(wire: Wire) -> Reach {
        match wire {
            Wire::Word(_) => Reach::Any,
            Wire::Ids(ids) => Reach::Only(ids),
        }
    }
}

impl From<Reach> for Wire {
    fn from(reach: Reach) -> Wire {
        match reach {
            Reach::Any => Wire::Word("any".into()),
            Reach::Only(ids) => Wire::Ids(ids),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assistant {
    pub id: String,
    /// What it called itself when it connected: "Claude", "Codex".
    pub name: String,
    /// `full` or `read`.
    pub access: String,
    pub servers: Reach,
    pub used_at: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AssistantServer {
    pub id: String,
    pub name: String,
    pub org: String,
}

/// The account's assistants, as `mcp_assistants` answers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Assistants {
    /// The address every assistant connects to.
    pub url: String,
    pub assistants: Vec<Assistant>,
    pub servers: Vec<AssistantServer>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Claude,
    OpenAi,
    Grok,
}

/// Whose mark an assistant wears, or `None` for one Dray has none for: another
/// company's would say it is somebody it isn't.
pub fn mark_of(name: &str) -> Option<Mark> {
    let name = name.trim().to_lowercase();
    let is = |makers: &[&str]| makers.iter().any(|m| name.starts_with(m));
    if is(&["claude"]) {
        Some(Mark::Claude)
    } else if is(&["chatgpt", "codex", "openai"]) {
        Some(Mark::OpenAi)
    } else if is(&["grok"]) {
        Some(Mark::Grok)
    } else {
        None
    }
}

/// "Used 3h ago", with "Read only" first where that is all it may do.
pub fn used_said(access: &str, used_at: &str, now: i64) -> String {
    let at = relative(used_at, now);
    let counts = at
        .strip_suffix(['m', 'h', 'd'])
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let used = match at.as_str() {
        "now" => "Used just now".into(),
        _ if counts => format!("Used {at} ago"),
        _ => format!("Used {at}"),
    };
    if access == "read" {
        format!("Read only · {used}")
    } else {
        used
    }
}

/// What the button says. A tick on a server the reader can't reach now has no
/// row to show for it, so it isn't counted.
pub fn reach_said(reach: &Reach, servers: &[AssistantServer]) -> String {
    let Reach::Only(ids) = reach else {
        return "Any server".into();
    };
    match servers.iter().filter(|s| ids.contains(&s.id)).count() {
        0 => "No servers".into(),
        1 => "1 server".into(),
        n => format!("{n} servers"),
    }
}

/// A server's name, with its org where another shares the name.
pub fn server_label(server: &AssistantServer, servers: &[AssistantServer]) -> String {
    if servers.iter().any(|s| s.id != server.id && s.name == server.name) {
        format!("{} · {}", server.name, server.org)
    } else {
        server.name.clone()
    }
}

#[cfg(test)]
mod tests {
    use ui_base::store::time::millis;
    use ui_base::{Value, json};

    use super::*;

    fn servers() -> Vec<AssistantServer> {
        [("a", "Mac", "Home"), ("b", "Mac", "Work"), ("c", "Box", "Work")]
            .map(|(id, name, org)| AssistantServer {
                id: id.into(),
                name: name.into(),
                org: org.into(),
            })
            .into()
    }

    fn only(ids: &[&str]) -> Reach {
        Reach::Only(ids.iter().map(|id| id.to_string()).collect())
    }

    #[test]
    fn wears_only_its_own_makers_mark() {
        assert_eq!(
            ["Claude Code", "ChatGPT", "codex", "Grok", "Cursor", "Not Claude"].map(mark_of),
            [
                Some(Mark::Claude),
                Some(Mark::OpenAi),
                Some(Mark::OpenAi),
                Some(Mark::Grok),
                None,
                None
            ]
        );
    }

    #[test]
    fn counts_only_the_ticks_the_list_can_show() {
        let said = |reach| reach_said(&reach, &servers());
        assert_eq!(said(Reach::Any), "Any server");
        assert_eq!(said(only(&["a"])), "1 server");
        assert_eq!(said(only(&["a", "c", "gone"])), "2 servers");
        assert_eq!(said(only(&["gone"])), "No servers");
    }

    #[test]
    fn names_the_org_where_two_servers_share_a_name() {
        let all = servers();
        let labels: Vec<_> = all.iter().map(|s| server_label(s, &all)).collect();
        assert_eq!(labels, ["Mac · Home", "Mac · Work", "Box"]);
    }

    #[test]
    fn says_when_it_was_used_and_read_only_first() {
        let at = "2026-03-04T12:00:00Z";
        let now = millis(at);
        assert_eq!(used_said("full", at, now), "Used just now");
        assert_eq!(used_said("read", at, now + 3 * 86_400_000), "Read only · Used 3d ago");
        assert_eq!(used_said("full", "2020-05-04T12:00:00Z", now), "Used May 4");
    }

    #[test]
    fn reach_crosses_the_wire_both_ways() {
        for wire in [json!("any"), json!(["a", "b"]), json!([])] {
            let reach: Reach = serde_json::from_value(wire.clone()).expect("a reach");
            assert_eq!(serde_json::to_value(&reach).unwrap_or(Value::Null), wire);
        }
    }
}

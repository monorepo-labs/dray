//! JSON-RPC on `/mcp`, in both of the protocol's eras. Since 2026-07-28 a
//! request stands alone: it names its version and capabilities in `_meta`,
//! repeats the version, method and tool in headers, and no `initialize` comes
//! first. Clients on 2025-11-25 and older still open with `initialize`, and
//! are answered as before. A request's own `_meta` says which it is.

use base64::Engine as _;
use hyper::{HeaderMap, StatusCode};
use serde_json::{json, Value};

use super::{auth::Access, tools};
use crate::sink::Sink;

const MODERN: &str = "2026-07-28";
/// Handshake revisions, newest first. Nothing here uses what changed between them.
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const HEADER_MISMATCH: i64 = -32020;
const UNSUPPORTED_VERSION: i64 = -32022;

/// How long a client may keep the tool list: it moves only with an update.
const LIST_TTL_MS: u64 = 5 * 60 * 1000;

/// Read by the assistant's model. ChatGPT may show it only the first 512
/// characters, so what must not be missed comes first.
const INSTRUCTIONS: &str = "Dray runs coding agents on this machine. start_session gives one a task and returns at once; \
    follow it with wait_for_session, calling again while timed_out is true. An open card means the agent is blocked on \
    the user: ask them, then use answer_card. Never answer a card yourself. \
    A bot is one ongoing chat that can start tasks of its own: message it with send_to_bot and follow it with wait_for_bot.";

/// An HTTP status, and the body where there is one.
pub type Reply = (StatusCode, Option<Value>);

/// A JSON-RPC error message.
pub fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Answers one POST's body.
pub async fn serve(bytes: &[u8], headers: &HeaderMap, access: Access, sink: &Sink) -> Reply {
    let Ok(message) = serde_json::from_slice::<Value>(bytes) else {
        return (StatusCode::BAD_REQUEST, Some(error(Value::Null, PARSE_ERROR, "parse error")));
    };
    // A batch is 2025-03-26's alone; answered in case an older client sends one.
    if let Value::Array(batch) = message {
        let mut answers = Vec::new();
        for one in batch {
            answers.extend(legacy(&one, access, sink).await);
        }
        return accepted((!answers.is_empty()).then_some(Value::Array(answers)));
    }
    if !message.is_object() {
        return (StatusCode::BAD_REQUEST, Some(error(Value::Null, INVALID_REQUEST, "not a JSON-RPC message")));
    }
    match era(&message, headers) {
        Era::Legacy => accepted(legacy(&message, access, sink).await),
        Era::Modern => match check(&message, headers) {
            Ok(()) => modern(&message, access, sink).await,
            Err(refused) => (StatusCode::BAD_REQUEST, Some(refused)),
        },
    }
}

/// A notification or a response gets no body: accepted, nothing to say.
fn accepted(answer: Option<Value>) -> Reply {
    match answer {
        Some(answer) => (StatusCode::OK, Some(answer)),
        None => (StatusCode::ACCEPTED, None),
    }
}

#[derive(Debug, PartialEq)]
enum Era {
    Legacy,
    Modern,
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|h| h.to_str().ok()).map(str::trim)
}

fn body_version(message: &Value) -> Option<&str> {
    message["params"]["_meta"][VERSION_KEY].as_str()
}

/// Which era a message speaks. The body decides; the header only where the
/// body says nothing, so a version named in either is refused if unknown
/// rather than read as a legacy call.
fn era(message: &Value, headers: &HeaderMap) -> Era {
    if message["method"] == "server/discover" {
        return Era::Modern;
    }
    match body_version(message).or_else(|| header(headers, "mcp-protocol-version")) {
        Some(version) if !LEGACY.contains(&version) => Era::Modern,
        _ => Era::Legacy,
    }
}

/// A modern request's required parts: the version and capabilities in its
/// `_meta`, and headers that agree with the body, so nothing in between can
/// be told one thing while this server does another.
fn check(message: &Value, headers: &HeaderMap) -> Result<(), Value> {
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    // Headers on a notification are left undefined by the spec.
    if id.is_null() {
        return Ok(());
    }
    let mismatch = |why: String| Err(error(id.clone(), HEADER_MISMATCH, &format!("Header mismatch: {why}")));
    let Some(version) = body_version(message) else {
        return Err(error(id, INVALID_PARAMS, &format!("_meta needs {VERSION_KEY}")));
    };
    match header(headers, "mcp-protocol-version") {
        Some(said) if said == version => {}
        Some(said) => return mismatch(format!("MCP-Protocol-Version is '{said}', the body says '{version}'")),
        None => return mismatch("MCP-Protocol-Version is missing".into()),
    }
    if version != MODERN {
        let mut refused = error(id, UNSUPPORTED_VERSION, "Unsupported protocol version");
        refused["error"]["data"] = json!({ "supported": versions(), "requested": version });
        return Err(refused);
    }
    if !message["params"]["_meta"][CAPABILITIES_KEY].is_object() {
        return Err(error(id, INVALID_PARAMS, &format!("_meta needs {CAPABILITIES_KEY}")));
    }
    let method = message["method"].as_str().unwrap_or_default();
    match header(headers, "mcp-method") {
        Some(said) if said == method => {}
        Some(said) => return mismatch(format!("Mcp-Method is '{said}', the body says '{method}'")),
        None => return mismatch("Mcp-Method is missing".into()),
    }
    if method == "tools/call" {
        let name = message["params"]["name"].as_str().unwrap_or_default();
        match header(headers, "mcp-name").map(decoded) {
            Some(Some(said)) if said == name => {}
            Some(Some(said)) => return mismatch(format!("Mcp-Name is '{said}', the body says '{name}'")),
            Some(None) => return mismatch("Mcp-Name is not valid Base64".into()),
            None => return mismatch("Mcp-Name is missing".into()),
        }
    }
    Ok(())
}

/// A header value, out of the `=?base64?…?=` a client wraps one in when it
/// isn't plain ASCII. `None` where the wrapping holds no text.
fn decoded(value: &str) -> Option<String> {
    match value.strip_prefix("=?base64?").and_then(|v| v.strip_suffix("?=")) {
        Some(inner) => String::from_utf8(base64::engine::general_purpose::STANDARD.decode(inner).ok()?).ok(),
        None => Some(value.to_string()),
    }
}

fn versions() -> Vec<&'static str> {
    std::iter::once(MODERN).chain(LEGACY).collect()
}

fn server_info() -> Value {
    json!({ "name": "dray", "title": "Dray", "version": env!("CARGO_PKG_VERSION") })
}

async fn modern(message: &Value, access: Access, sink: &Sink) -> Reply {
    let Some(id) = message.get("id").filter(|id| !id.is_null()).cloned() else {
        return (StatusCode::ACCEPTED, None);
    };
    let method = message["method"].as_str().unwrap_or_default();
    let mut result = match method {
        "server/discover" => json!({
            "supportedVersions": versions(),
            "capabilities": { "tools": {} },
            "instructions": INSTRUCTIONS,
            "ttlMs": LIST_TTL_MS,
            "cacheScope": "private",
        }),
        // Private: what a grant sees depends on its access.
        "tools/list" => json!({ "tools": tools::list(access), "ttlMs": LIST_TTL_MS, "cacheScope": "private" }),
        "tools/call" => match tools::call(&message["params"], access, sink).await {
            Some(result) => result,
            None => return (StatusCode::OK, Some(unknown_tool(id, message))),
        },
        _ => {
            let refused = error(id, METHOD_NOT_FOUND, &format!("Method not found: {method}"));
            return (StatusCode::NOT_FOUND, Some(refused));
        }
    };
    result["resultType"] = json!("complete");
    result["_meta"] = json!({ SERVER_KEY: server_info() });
    (StatusCode::OK, Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })))
}

/// One message from a client that opened with `initialize`; `None` for a
/// notification or a response.
async fn legacy(message: &Value, access: Access, sink: &Sink) -> Option<Value> {
    let id = message.get("id").filter(|id| !id.is_null()).cloned()?;
    let method = message.get("method")?.as_str().unwrap_or_default();
    let params = &message["params"];
    let result = match method {
        "initialize" => initialize(params),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::list(access) }),
        "tools/call" => match tools::call(params, access, sink).await {
            Some(result) => result,
            None => return Some(unknown_tool(id, message)),
        },
        _ => return Some(error(id, METHOD_NOT_FOUND, &format!("Method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn unknown_tool(id: Value, message: &Value) -> Value {
    let name = message["params"]["name"].as_str().unwrap_or_default();
    error(id, INVALID_PARAMS, &format!("Unknown tool: {name}"))
}

fn initialize(params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = LEGACY.iter().find(|v| **v == asked).unwrap_or(&LEGACY[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": server_info(),
        "instructions": INSTRUCTIONS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        pairs.iter().map(|(k, v)| (hyper::header::HeaderName::from_static(k), v.parse().unwrap())).collect()
    }

    fn call(version: &str) -> Value {
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "list_bots", "arguments": {},
            "_meta": { VERSION_KEY: version, CAPABILITIES_KEY: {} },
        } })
    }

    fn code(refused: Result<(), Value>) -> i64 {
        refused.unwrap_err()["error"]["code"].as_i64().unwrap()
    }

    #[test]
    fn a_handshake_clients_calls_stay_legacy() {
        let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        assert_eq!(era(&list, &headers(&[])), Era::Legacy);
        assert_eq!(era(&list, &headers(&[("mcp-protocol-version", "2025-11-25")])), Era::Legacy);
        assert_eq!(era(&list, &headers(&[("mcp-protocol-version", MODERN)])), Era::Modern);
        assert_eq!(era(&call(MODERN), &headers(&[])), Era::Modern);
        assert_eq!(era(&json!({ "id": 1, "method": "server/discover" }), &headers(&[])), Era::Modern);
    }

    #[test]
    fn a_modern_call_needs_headers_that_match_its_body() {
        let good = [("mcp-protocol-version", MODERN), ("mcp-method", "tools/call"), ("mcp-name", "list_bots")];
        assert!(check(&call(MODERN), &headers(&good)).is_ok());
        for missing in 0..good.len() {
            let mut some = good.to_vec();
            some.remove(missing);
            assert_eq!(code(check(&call(MODERN), &headers(&some))), HEADER_MISMATCH, "without {}", good[missing].0);
        }
        let other = [good[0], good[1], ("mcp-name", "start_session")];
        assert_eq!(code(check(&call(MODERN), &headers(&other))), HEADER_MISMATCH);
    }

    #[test]
    fn an_encoded_name_is_read_before_it_is_compared() {
        assert_eq!(decoded("=?base64?bGlzdF9ib3Rz?=").as_deref(), Some("list_bots"));
        assert_eq!(decoded("list_bots").as_deref(), Some("list_bots"));
        assert_eq!(decoded("=?base64?%%%?="), None);
    }

    #[test]
    fn an_unknown_version_names_the_ones_spoken() {
        let asked = headers(&[("mcp-protocol-version", "1900-01-01"), ("mcp-method", "tools/call"), ("mcp-name", "list_bots")]);
        let refused = check(&call("1900-01-01"), &asked).unwrap_err();
        assert_eq!(refused["error"]["code"], UNSUPPORTED_VERSION);
        assert_eq!(refused["error"]["data"]["supported"][0], MODERN);
        assert_eq!(refused["error"]["data"]["requested"], "1900-01-01");
    }

    #[test]
    fn a_request_without_its_required_meta_is_malformed() {
        let modern = headers(&[("mcp-protocol-version", MODERN), ("mcp-method", "tools/list")]);
        assert_eq!(code(check(&json!({ "id": 1, "method": "tools/list" }), &modern)), INVALID_PARAMS);
        let bare = json!({ "id": 1, "method": "tools/list", "params": { "_meta": { VERSION_KEY: MODERN } } });
        assert_eq!(code(check(&bare, &modern)), INVALID_PARAMS);
    }

    #[test]
    fn a_version_the_client_asks_for_is_echoed_when_spoken() {
        assert_eq!(initialize(&json!({ "protocolVersion": "2025-06-18" }))["protocolVersion"], "2025-06-18");
        // A handshake never settles on the revision that has none.
        assert_eq!(initialize(&json!({ "protocolVersion": MODERN }))["protocolVersion"], LEGACY[0]);
    }

    #[test]
    fn the_rule_about_cards_survives_a_cut_at_512() {
        let head: String = INSTRUCTIONS.chars().take(512).collect();
        assert!(head.contains("Never answer a card yourself."));
    }

    #[test]
    fn a_read_only_grant_is_never_shown_a_tool_that_changes_anything() {
        let read: Vec<Value> = tools::list(Access::Read);
        assert!(read.iter().all(|t| t["annotations"]["readOnlyHint"] == true));
        assert!(tools::list(Access::Full).len() > read.len());
    }
}

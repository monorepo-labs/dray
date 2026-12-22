//! Remote MCP: every Dray server answers the Model Context Protocol at
//! `/mcp`, on the listener the app's WebSocket uses and so at Remote access's
//! public address, letting Grok Bot, Claude or ChatGPT start and follow
//! sessions here (#858). Sign-in is this server's own OAuth ([`auth`]), the
//! reader proving who they are at drayhq.com ([`account`]) or with a pairing
//! code, and only on a server linked to an org. An assistant with no browser
//! signs in by link and code ([`device`]), and `GET /mcp` tells one how
//! ([`guide`]). The tools are in [`tools`]. See MCP-PLAN.md.
//!
//! Streamable HTTP in its plainest form: each POST answered with one JSON
//! body ([`protocol`]), no session id and no SSE stream, since nothing here is
//! pushed and a stateless server survives a restart mid-conversation.

mod account;
mod auth;
mod client_doc;
mod commands;
mod device;
mod guide;
mod protocol;
mod tools;

use std::convert::Infallible;

use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Bytes, header, Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use tokio::net::TcpStream;

pub use auth::{assistants, pair, revoke, AssistantSummary, Owner, Pairing, CHANGED};
pub use tools::for_machine;

use crate::sink::Sink;

const BODY_LIMIT: usize = 1 << 20;
/// Bounds a whole connection: `wait_for_session` holds a request for 50s.
const CONNECTION_LIFE: std::time::Duration = std::time::Duration::from_secs(120);

/// Whether a request line belongs here rather than to the WebSocket.
pub fn routes(line: &str) -> bool {
    let target = line.split(' ').nth(1).unwrap_or_default();
    let path = target.split('?').next().unwrap_or_default();
    path == "/mcp" || path.starts_with("/.well-known/oauth-") || path.starts_with("/oauth/")
}

/// Serves one connection. Not kept alive: each request is a fresh connect, so
/// an idle client holds no task in the listener's set.
pub async fn serve(stream: TcpStream, sink: Sink) -> anyhow::Result<()> {
    let port = stream.local_addr()?.port();
    let service = hyper::service::service_fn(move |req| {
        let sink = sink.clone();
        async move { Ok::<_, Infallible>(handle(req, sink, port).await) }
    });
    let connection = hyper::server::conn::http1::Builder::new()
        .keep_alive(false)
        .serve_connection(TokioIo::new(stream), service);
    tokio::time::timeout(CONNECTION_LIFE, connection).await.map_err(|_| anyhow::anyhow!("mcp connection timed out"))??;
    Ok(())
}

type Answer = Response<Full<Bytes>>;

fn reply(status: u16, content_type: &str, body: impl Into<Bytes>) -> Answer {
    let mut answer = Response::new(Full::new(body.into()));
    *answer.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if !content_type.is_empty() {
        answer.headers_mut().insert(header::CONTENT_TYPE, content_type.parse().expect("static header"));
    }
    answer.headers_mut().insert(header::CACHE_CONTROL, "no-store".parse().expect("static header"));
    answer
}

fn json_reply(status: u16, body: &Value) -> Answer {
    reply(status, "application/json", body.to_string())
}

/// This server's own origin as the client reached it. Behind Remote access the
/// tunnel ends TLS in this process and passes the public `Host` through, and
/// the OAuth `resource` must equal the URL the reader pasted, so the origin is
/// read off each request rather than stored.
fn base_url(req: &Request<hyper::body::Incoming>) -> String {
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("127.0.0.1");
    let local = ["localhost", "127.0.0.1", "[::1]"]
        .iter()
        .any(|l| host.strip_prefix(l).is_some_and(|rest| rest.is_empty() || rest.starts_with(':')));
    format!("{}://{host}", if local { "http" } else { "https" })
}

/// Where drayhq.com may send the browser back to: this server as it really
/// is, never as `Host` claims. A spoofed `Host` would otherwise send a signed
/// assertion to someone else's address, to be replayed here. Loopback keeps
/// its host but takes the port this listener is on; anything else must be
/// Remote access's own address.
fn return_base(base: &str, port: u16) -> Option<String> {
    if let Some(authority) = base.strip_prefix("http://") {
        // `base_url` writes `http` for loopback hosts alone.
        let host = if authority.starts_with('[') {
            authority.split_inclusive(']').next()?
        } else {
            authority.split(':').next()?
        };
        return Some(format!("http://{host}:{port}"));
    }
    let public = crate::remote_access::get_remote_access().address?.replacen("wss://", "https://", 1);
    let public = public.trim_end_matches('/');
    (base == public).then(|| public.to_string())
}

/// The assistants that run in a browser tab or say which site they act for.
const ASSISTANT_ORIGINS: [&str; 6] = [
    "https://claude.ai",
    "https://claude.com",
    "https://chatgpt.com",
    "https://grok.com",
    "https://www.cursor.com",
    "https://cursor.com",
];

/// Whether a page may call `/mcp`, by the `Origin` its browser sends: this
/// server's own, a local tool's, or an assistant's. Most clients are servers
/// and send none. The spec asks for this against DNS rebinding; the token is
/// what admits a call.
fn welcome_origin(req: &Request<hyper::body::Incoming>, base: &str) -> bool {
    let Some(origin) = req.headers().get(header::ORIGIN) else { return true };
    origin.to_str().is_ok_and(|o| origin_ok(o, base))
}

fn origin_ok(origin: &str, base: &str) -> bool {
    // Its own address off the tunnel, never off `Host`, which a rebinding
    // page controls.
    let own = base.starts_with("https://") && origin == base && return_base(base, 0).is_some();
    own || crate::serve::local_origin(origin) || ASSISTANT_ORIGINS.contains(&origin)
}

async fn body(req: Request<hyper::body::Incoming>) -> Option<Bytes> {
    Limited::new(req.into_body(), BODY_LIMIT).collect().await.ok().map(|b| b.to_bytes())
}

async fn handle(req: Request<hyper::body::Incoming>, sink: Sink, port: u16) -> Answer {
    let base = base_url(&req);
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or_default().to_string();
    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .map(str::to_string);
    match (req.method().clone(), path.as_str()) {
        (Method::GET, "/.well-known/oauth-protected-resource" | "/.well-known/oauth-protected-resource/mcp") => {
            json_reply(200, &auth::resource_metadata(&base))
        }
        (Method::GET, "/.well-known/oauth-authorization-server" | "/.well-known/oauth-authorization-server/mcp") => {
            json_reply(200, &auth::server_metadata(&base))
        }
        (Method::POST, "/oauth/register") => match body(req).await {
            Some(bytes) => {
                let (status, answer) = auth::register(&bytes).await;
                json_reply(status, &answer)
            }
            None => json_reply(413, &json!({ "error": "invalid_request" })),
        },
        (Method::GET, "/oauth/authorize") => {
            let (ask, _) = auth::AuthorizeAsk::from_pairs(form_urlencoded::parse(query.as_bytes()));
            page(auth::authorize_page(&ask, &sink).await, &query, &base)
        }
        (Method::POST, "/oauth/authorize") => {
            let Some(bytes) = body(req).await else { return json_reply(413, &json!({ "error": "invalid_request" })) };
            let (ask, typed) = auth::AuthorizeAsk::from_pairs(form_urlencoded::parse(&bytes));
            let echoed: String = form_urlencoded::Serializer::new(String::new())
                .extend_pairs(form_urlencoded::parse(&bytes).filter(|(k, _)| !FORM_FIELDS.contains(&&**k)))
                .finish();
            let typed = typed.unwrap_or(auth::Typed::Code(String::new()));
            page(auth::authorize(&ask, typed, &base, return_base(&base, port).as_deref(), &sink).await, &echoed, &base)
        }
        (Method::GET, "/oauth/dray") => {
            let cookies = req.headers().get(header::COOKIE).and_then(|c| c.to_str().ok()).unwrap_or_default().to_string();
            let began = |state: &str| cookies.split(';').any(|c| c.trim() == began_cookie(state, &base));
            page(auth::dray_return(&query, &base, began, &sink).await, "", &base)
        }
        (Method::POST, "/oauth/device_authorization") => match body(req).await {
            Some(bytes) => {
                let (status, answer) = device::start(&bytes, &base, &sink).await;
                json_reply(status, &answer)
            }
            None => json_reply(413, &json!({ "error": "invalid_request" })),
        },
        (Method::GET, "/oauth/device") => {
            let (ask, _) = auth::AuthorizeAsk::from_pairs(form_urlencoded::parse(query.as_bytes()));
            page(auth::device_page(&ask, &sink).await, &query, &base)
        }
        (Method::POST, "/oauth/token") => match body(req).await {
            Some(bytes) => {
                let (status, answer) = auth::token(&bytes, &sink).await;
                json_reply(status, &answer)
            }
            None => json_reply(413, &json!({ "error": "invalid_request" })),
        },
        (Method::POST, "/mcp") if !welcome_origin(&req, &base) => {
            json_reply(403, &protocol::error(Value::Null, -32600, "origin not allowed"))
        }
        (Method::POST, "/mcp") => {
            let caller = match &bearer {
                Some(token) => auth::check(token).await,
                None => None,
            };
            let Some(caller) = caller else { return unauthorized(&base) };
            match account::admit(&sink, &caller.user).await {
                account::Admit::Yes => {}
                // Not a 401: that would send the assistant to sign in again,
                // and a sign-in needs the site too.
                account::Admit::Unreachable => {
                    let why = "Can't reach drayhq.com to check this account's access. Try again in a minute.";
                    return json_reply(503, &protocol::error(Value::Null, -32000, why));
                }
                account::Admit::Unlinked => return unauthorized(&base),
                account::Admit::Refused => {
                    auth::forget(&caller.grant, &sink).await;
                    return unauthorized(&base);
                }
            }
            let headers = req.headers().clone();
            match body(req).await {
                Some(bytes) => match protocol::serve(&bytes, &headers, caller.access, &sink).await {
                    (status, Some(answer)) => json_reply(status.as_u16(), &answer),
                    (status, None) => reply(status.as_u16(), "", ""),
                },
                None => json_reply(413, &protocol::error(Value::Null, -32600, "request too large")),
            }
        }
        // Someone holding the address and wanting in, not a client after a stream.
        (Method::GET, "/mcp") if bearer.is_none() && !wants_stream(&req) => {
            let text = if reads_pages(&req) { guide::pointer(&base) } else { guide::text(&base) };
            reply(200, "text/plain; charset=utf-8", text)
        }
        // No server-sent stream and no sessions to end: both are optional.
        (Method::GET | Method::DELETE, "/mcp") => {
            let mut answer = reply(405, "", "");
            answer.headers_mut().insert(header::ALLOW, "POST".parse().expect("static header"));
            answer
        }
        _ => reply(404, "", ""),
    }
}

fn accepts(req: &Request<hyper::body::Incoming>, kind: &str) -> bool {
    req.headers().get(header::ACCEPT).and_then(|a| a.to_str().ok()).is_some_and(|a| a.contains(kind))
}

fn wants_stream(req: &Request<hyper::body::Incoming>) -> bool {
    accepts(req, "text/event-stream")
}

/// A browser, or an assistant's page-reading tool, which asks for these where
/// `curl` takes anything.
fn reads_pages(req: &Request<hyper::body::Incoming>) -> bool {
    accepts(req, "text/html") || accepts(req, "text/markdown")
}

/// The cookie that says this browser began the sign-in `state`, as `name=value`.
/// Without it a link to drayhq.com's half, sent to someone on the allow list,
/// would connect the sender's assistant as them. `__Host-` keeps another
/// machine under the relay's domain from planting one.
fn began_cookie(state: &str, base: &str) -> String {
    let hash = auth::hash(state);
    let prefix = if base.starts_with("https://") { "__Host-" } else { "" };
    format!("{prefix}dray_sign_in_{}={}", &hash[..8], &hash[8..])
}

/// The sign-in page's own fields, never echoed back into its hidden inputs.
const FORM_FIELDS: [&str; 2] = ["pairing_code", "via"];

/// A `/mcp` call with no good token. The pointer is what starts sign-in:
/// Claude ignores it on anything but a 401.
fn unauthorized(base: &str) -> Answer {
    let how = format!("Not signed in. GET {base}/mcp says how to connect, in plain text.");
    let mut answer = json_reply(401, &json!({ "error": "invalid_token", "error_description": how }));
    let challenge = format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\"");
    answer.headers_mut().insert(header::WWW_AUTHENTICATE, challenge.parse().expect("ascii header"));
    answer
}

/// The sign-in page, or where it sends the browser.
fn page(page: auth::Page, query: &str, base: &str) -> Answer {
    match page {
        auth::Page::ToSite { url, state } => {
            let mut answer = reply(302, "", "");
            let secure = if base.starts_with("https://") { "; Secure" } else { "" };
            let cookie = format!("{}; Path=/; Max-Age=600; HttpOnly; SameSite=Lax{secure}", began_cookie(&state, base));
            match (url.parse(), cookie.parse()) {
                (Ok(location), Ok(cookie)) => {
                    answer.headers_mut().insert(header::LOCATION, location);
                    answer.headers_mut().insert(header::SET_COOKIE, cookie);
                    answer
                }
                _ => html(400, &refused("drayhq.com answered with an address a browser can't open.")),
            }
        }
        auth::Page::TypeCode { error } => html(if error.is_some() { 400 } else { 200 }, &type_code(error.as_deref())),
        auth::Page::Settled { client, connected } => html(200, &settled(&client, connected)),
        auth::Page::Redirect(target) => {
            let mut answer = reply(302, "", "");
            match target.parse() {
                Ok(location) => {
                    answer.headers_mut().insert(header::LOCATION, location);
                    answer
                }
                Err(_) => html(400, &refused("The address this sign-in returns to is not one a browser can open.")),
            }
        }
        auth::Page::Refused(why) => html(400, &refused(&why)),
        auth::Page::Unlinked => html(403, &unlinked()),
        auth::Page::Ask { client, redirect_host, site, error, pairing, code } => {
            let status = if error.is_some() { 401 } else { 200 };
            html(status, &ask(&client, &redirect_host, &site, error.as_deref(), pairing, code.as_deref(), query))
        }
    }
}

fn html(status: u16, body: &str) -> Answer {
    let mut answer = reply(status, "text/html; charset=utf-8", body.to_string());
    // The page is the one thing here a browser renders, so it may not be
    // framed. No `form-action`: Chrome applies it to the redirect after the
    // post, and `*` does not cover `cursor://` or a loopback port.
    answer.headers_mut().insert("x-frame-options", "DENY".parse().expect("static header"));
    answer.headers_mut().insert(
        "content-security-policy",
        "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'".parse().expect("static header"),
    );
    answer
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// drayhq.com's account pages in plain CSS: hairlines, mono uppercase labels,
/// one filled button. Inter where it is installed; nothing is fetched.
const STYLE: &str = "\
:root{color-scheme:dark;--fg:#fff;--bg:#000;--muted:#7C7C7C;--line:rgba(255,255,255,.2);--focus:rgba(255,255,255,.6);\
--fill:#fff;--on-fill:#0B0B0F;--hover:rgba(255,255,255,.1)}\
@media(prefers-color-scheme:light){:root{color-scheme:light;--fg:#0A0A0A;--bg:#F4F4F2;--muted:#8A8A8A;--line:rgba(0,0,0,.15);\
--focus:rgba(0,0,0,.5);--fill:#0A0A0A;--on-fill:#fff;--hover:rgba(0,0,0,.05)}}\
*{box-sizing:border-box}body{margin:0;min-height:100vh;background:var(--bg);color:var(--fg);-webkit-font-smoothing:antialiased;\
font:14px/1.5 Inter,-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif}\
main{max-width:604px;margin:0 auto;padding:40px 20px 120px}\
.label,summary,.secondary{font:11px/14px ui-monospace,Menlo,monospace;letter-spacing:.06em;text-transform:uppercase}\
.label{color:var(--muted);margin:0}\
h1{margin:0;padding-top:64px;font-size:28px;line-height:32px;font-weight:400;letter-spacing:-.03em;text-wrap:balance}\
@media(min-width:640px){h1{padding-top:101px;font-size:36px;line-height:40px}}\
.lead{margin:16px 0 0;font-size:16px;line-height:24px;letter-spacing:-.01em;color:var(--muted)}\
b,code{color:var(--fg);font-weight:500}code{font:13px ui-monospace,Menlo,monospace}\
.primary{display:inline-flex;align-items:center;height:40px;padding:0 16px;border:0;border-radius:6px;background:var(--fill);\
color:var(--on-fill);font-family:inherit;font-size:14px;line-height:20px;font-weight:500;cursor:pointer;box-shadow:inset 0 -1px 0 #4D4C4C,0 1px 2px #00000040}\
.primary:hover{opacity:.9}\
.secondary{height:40px;padding:0 16px;border:1px solid var(--line);background:transparent;color:var(--fg);cursor:pointer;flex-shrink:0}\
.secondary:hover{background:var(--hover)}\
.actions{margin-top:40px}\
details{margin-top:32px;border-top:1px solid var(--line);padding-top:20px}\
summary{color:var(--muted);cursor:pointer;width:max-content}summary:hover{color:var(--fg)}\
.row{display:flex;gap:8px;max-width:360px;margin-top:16px}\
input{height:40px;width:100%;padding:0 12px;border:1px solid var(--line);border-radius:0;background:transparent;color:var(--fg);outline:none;\
font:14px ui-monospace,Menlo,monospace;letter-spacing:.12em;text-transform:uppercase}input:focus{border-color:var(--focus)}\
input::placeholder{color:#5C5C5C}\
.error{margin:16px 0 0;font-size:13px;color:#FF5A4E}\
.small{margin:12px 0 0;font-size:13px;color:var(--muted)}.foot{margin-top:32px}";

fn document(body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Connect to Dray</title><style>{STYLE}</style></head><body><main><p class=\"label\">Dray</p>{body}</main></body></html>"
    )
}

fn ask(client: &str, redirect_host: &str, site: &str, error: Option<&str>, pairing: bool, code: Option<&str>, query: &str) -> String {
    let machine = escape(&dray_proto::machine_name());
    let hidden: String = form_urlencoded::parse(query.as_bytes())
        .filter(|(k, _)| !FORM_FIELDS.contains(&&**k))
        .map(|(k, v)| format!("<input type=\"hidden\" name=\"{}\" value=\"{}\">", escape(&k), escape(&v)))
        .collect();
    let error = error.map(|e| format!("<p class=\"error\">{}</p>", escape(e))).unwrap_or_default();
    let (open, focus) = if pairing { (" open", " autofocus") } else { ("", "") };
    let check = code
        .map(|c| {
            format!(
                "<p class=\"lead\">Your assistant shows the code <code>{}</code>. If it shows another one, or you didn't ask to \
                 connect anything, close this page.</p>",
                escape(c)
            )
        })
        .unwrap_or_default();
    let foot = match code {
        Some(_) => String::new(),
        None => format!("<p class=\"small foot\">Sends you back to <b>{}</b>.</p>", escape(redirect_host)),
    };
    document(&format!(
        "<h1>Connect {client} to Dray on {machine}.</h1>\
         <p class=\"lead\">It will be able to do what you can do with Dray here: run coding agents, pass on your answers to them, \
         and use their terminals and browsers, on this machine and the ones it reaches. \
         Sign in with your Dray account to allow it.</p>{check}{error}\
         <form class=\"actions\" method=\"post\" action=\"/oauth/authorize\">{hidden}<input type=\"hidden\" name=\"via\" value=\"dray\">\
         <button class=\"primary\" type=\"submit\">Continue with {site}</button></form>\
         <details{open}><summary>Use a pairing code</summary>\
         <form method=\"post\" action=\"/oauth/authorize\">{hidden}<div class=\"row\">\
         <input name=\"pairing_code\" placeholder=\"ABCD-EFGH\" aria-label=\"Pairing code\" autocomplete=\"off\" autocapitalize=\"characters\" \
         spellcheck=\"false\" maxlength=\"12\" required{focus}><button class=\"secondary\" type=\"submit\">Connect</button></div></form>\
         <p class=\"small\">Get a code in Dray: Settings, Servers, Connect an assistant. Or run <code>dray server assistant add</code>.</p>\
         </details>{foot}",
        client = escape(client),
        site = escape(site),
    ))
}

/// The device page opened without its code.
fn type_code(error: Option<&str>) -> String {
    let error = error.map(|e| format!("<p class=\"error\">{}</p>", escape(e))).unwrap_or_default();
    document(&format!(
        "<h1>Connect an assistant.</h1><p class=\"lead\">Enter the code your assistant shows.</p>{error}\
         <form method=\"get\" action=\"/oauth/device\"><div class=\"row\">\
         <input name=\"user_code\" placeholder=\"ABCD-EFGH\" aria-label=\"Code\" autocomplete=\"off\" autocapitalize=\"characters\" \
         spellcheck=\"false\" maxlength=\"12\" required autofocus><button class=\"secondary\" type=\"submit\">Continue</button></div></form>"
    ))
}

fn settled(client: &str, connected: bool) -> String {
    let client = escape(client);
    document(&match connected {
        true => format!(
            "<h1>{client} is connected.</h1><p class=\"lead\">Go back to it: it carries on by itself. \
             Sign it out any time in Dray, under Settings, Servers.</p>"
        ),
        false => format!("<h1>Not connected.</h1><p class=\"lead\">{client} got no access. You can close this page.</p>"),
    })
}

fn unlinked() -> String {
    document(&format!(
        "<h1>{} isn't linked to a Dray account.</h1>\
         <p class=\"lead\">Link it, then connect again: run <code>dray login</code> on it, or sign in from the Dray app.</p>",
        escape(&dray_proto::machine_name())
    ))
}

fn refused(why: &str) -> String {
    document(&format!("<h1>Can't connect.</h1><p class=\"lead\">{}</p>", escape(why)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mcp_and_oauth_paths_are_routed_here() {
        assert!(routes("POST /mcp HTTP/1.1"));
        assert!(routes("GET /.well-known/oauth-protected-resource/mcp HTTP/1.1"));
        assert!(routes("GET /oauth/authorize?client_id=x HTTP/1.1"));
        assert!(!routes("GET / HTTP/1.1"), "the WebSocket upgrade");
        assert!(!routes("GET /mcpx HTTP/1.1"));
        assert!(!routes("GET /file?path=%2Fmcp HTTP/1.1"));
    }

    #[test]
    fn the_return_address_is_this_server_not_what_host_says() {
        assert_eq!(return_base("http://127.0.0.1:9999", 47811).as_deref(), Some("http://127.0.0.1:47811"));
        assert_eq!(return_base("http://[::1]:1", 47811).as_deref(), Some("http://[::1]:47811"));
        assert_eq!(return_base("http://localhost", 47811).as_deref(), Some("http://localhost:47811"));
        assert_eq!(return_base("https://evil.test", 47811), None, "not Remote access's address");
    }

    #[test]
    fn a_sign_in_is_known_by_the_browser_that_began_it() {
        let secure = began_cookie("state", "https://abc.relay.drayhq.com");
        assert!(secure.starts_with("__Host-dray_sign_in_"));
        assert!(!secure.contains("state"), "the state itself is never handed over");
        assert_ne!(secure, began_cookie("other", "https://abc.relay.drayhq.com"));
    }

    #[test]
    fn a_page_elsewhere_may_not_call_this_server() {
        let base = "https://abc.relay.drayhq.com";
        assert!(origin_ok("http://localhost:6274", base), "a local inspector");
        assert!(origin_ok("https://claude.ai", base));
        assert!(!origin_ok("https://evil.example", base));
        assert!(!origin_ok("https://claude.ai.evil.example", base));
        assert!(!origin_ok("https://evil.example", "https://evil.example"), "a rebound Host vouches for nothing");
        assert!(!origin_ok("null", base));
    }
}

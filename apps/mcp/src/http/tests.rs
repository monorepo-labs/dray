//! Over real sockets, with a made-up drayhq.com and a server dialling in.

use dray_mcp::{
    jwt::Signer,
    wire::{Ask, Reply, Tell},
};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

use super::*;

const ORIGIN: &str = "https://mcp.example";

/// What the made-up site says, changed as a test goes.
struct Site_ {
    signer: Signer,
    /// The status and body for any token.
    session: Mutex<(u16, Value)>,
    asked: std::sync::atomic::AtomicU32,
    /// Holds the next answer back once it is made.
    late: Mutex<Option<Arc<tokio::sync::Notify>>>,
}

async fn site() -> (String, Arc<Site_>) {
    let state = Arc::new(Site_ {
        signer: Signer::new(),
        session: Mutex::new((200, json!({ "access": "full", "servers": [{ "id": "s1", "name": "Mac", "org": "Home", "seenAt": null, "permit": "p" }], "permitFor": 60 }))),
        asked: Default::default(),
        late: Default::default(),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let shared = state.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let shared = shared.clone();
            let handler = hyper::service::service_fn(move |req: Request<Incoming>| {
                let shared = shared.clone();
                async move {
                    Ok::<_, Infallible>(match req.uri().path() {
                        "/api/auth/jwks" => json_reply(StatusCode::OK, &shared.signer.jwks()),
                        "/api/mcp/session" => {
                            assert_eq!(req.headers()["authorization"], "Bearer secret");
                            shared.asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let (status, body) = shared.session.lock().unwrap().clone();
                            let late = shared.late.lock().unwrap().take();
                            if let Some(late) = late {
                                late.notified().await;
                            }
                            json_reply(StatusCode::from_u16(status).unwrap(), &body)
                        }
                        _ => reply(StatusCode::NOT_FOUND, "", ""),
                    })
                }
            });
            tokio::spawn(hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), handler));
        }
    });
    (base, state)
}

async fn service(site: &str) -> (String, Arc<Service>) {
    serve(Service::new(ORIGIN.into(), Site::new(site.into(), "secret".into()))).await
}

async fn serve(service: Service) -> (String, Arc<Service>) {
    let service = Arc::new(service);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap().to_string();
    tokio::spawn(listen(listener, service.clone(), None));
    (at, service)
}

fn ticket(state: &Site_, over: Value) -> String {
    let mut claims = json!({ "use": "mcp-link", "sub": "s1", "aud": ORIGIN, "exp": chrono::Utc::now().timestamp() + 600 });
    claims.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    state.signer.sign(&claims)
}

async fn dial_in(at: &str, ticket: &str) -> Result<WebSocketStream<TcpStream>, u16> {
    let mut request = format!("ws://{at}{}", wire::PATH).into_client_request().unwrap();
    request.headers_mut().insert("authorization", format!("Bearer {ticket}").parse().unwrap());
    let stream = TcpStream::connect(at).await.unwrap();
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((ws, _)) => Ok(ws),
        Err(tokio_tungstenite::tungstenite::Error::Http(no)) => Err(no.status().as_u16()),
        Err(e) => panic!("{e}"),
    }
}

async fn post(at: &str, token: Option<&str>, origin: Option<&str>, body: Value) -> reqwest::Response {
    post_to(&format!("{at}/mcp"), token, origin, body).await
}

async fn post_to(url: &str, token: Option<&str>, origin: Option<&str>, body: Value) -> reqwest::Response {
    let mut req = reqwest::Client::new().post(format!("http://{url}")).json(&body);
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    if let Some(origin) = origin {
        req = req.header("origin", origin);
    }
    req.send().await.unwrap()
}

fn tool(name: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": {} } })
}

#[tokio::test]
async fn a_call_crosses_from_the_assistant_to_the_server_and_back() {
    let (base, state) = site().await;
    let (at, service) = service(&base).await;
    let mut line = dial_in(&at, &ticket(&state, json!({}))).await.unwrap();
    let server = tokio::spawn(async move {
        while let Some(Ok(message)) = line.next().await {
            let Message::Text(text) = message else { continue };
            let Ask::Call { id, permit, tool, .. } = serde_json::from_str(&text).unwrap() else { panic!("no find with one server") };
            assert_eq!((permit.as_str(), tool.as_str()), ("p", "list_projects"));
            // Far past what is read at a time.
            let tell = Tell::Answer { id, reply: Reply::Ok(json!({ "projects": [], "text": "x".repeat(2 << 20) })) };
            line.send(Message::Text(serde_json::to_string(&tell).unwrap().into())).await.unwrap();
        }
    });
    let answer: Value = post(&at, Some("dma_a"), None, tool("list_projects")).await.json().await.unwrap();
    let content = &answer["result"]["structuredContent"];
    assert_eq!((&content["projects"], &content["machine"]), (&json!([]), &json!("Mac")));
    assert_eq!(content["text"].as_str().map(str::len), Some(2 << 20));
    assert!(service.lines.online("s1"));
    server.abort();
}

/// Two calls at once, a sign-out between them, and the first answered last.
#[tokio::test]
async fn a_late_yes_never_undoes_a_no() {
    let (base, state) = site().await;
    let (at, _) = service(&base).await;
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let late = Arc::new(tokio::sync::Notify::new());
    *state.late.lock().unwrap() = Some(late.clone());
    let first = tokio::spawn({
        let (at, list) = (at.clone(), list.clone());
        async move { post(&at, Some("dma_a"), None, list).await.status() }
    });
    while state.late.lock().unwrap().is_some() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    *state.session.lock().unwrap() = (401, json!({}));
    assert_eq!(post(&at, Some("dma_a"), None, list.clone()).await.status(), 401);
    late.notify_one();
    first.await.unwrap();
    assert_eq!(post(&at, Some("dma_a"), None, list).await.status(), 401);
}

#[tokio::test]
async fn only_a_good_ticket_opens_a_line() {
    let (base, state) = site().await;
    let (at, service) = service(&base).await;
    for bad in [json!({ "use": "mcp-permit" }), json!({ "aud": "https://other.example" }), json!({ "exp": 1000 })] {
        assert_eq!(dial_in(&at, &ticket(&state, bad)).await.err(), Some(401));
    }
    let forged = Signer::new().sign(&json!({ "use": "mcp-link", "sub": "s1", "aud": ORIGIN, "exp": i64::MAX }));
    assert_eq!(dial_in(&at, &forged).await.err(), Some(401));
    assert!(!service.lines.online("s1"));

    // One that renews as another server is hung up on.
    let mut line = dial_in(&at, &ticket(&state, json!({}))).await.unwrap();
    assert!(service.lines.wait_for("s1", Duration::from_secs(2)).await);
    let other = Tell::Ticket { ticket: ticket(&state, json!({ "sub": "s2" })) };
    line.send(Message::Text(serde_json::to_string(&other).unwrap().into())).await.unwrap();
    while let Some(Ok(message)) = line.next().await {
        if message.is_close() {
            break;
        }
    }
    assert!(!service.lines.online("s1") && !service.lines.online("s2"));
}

#[tokio::test]
async fn a_caller_with_no_good_token_is_sent_to_sign_in() {
    let (base, state) = site().await;
    let (at, _) = service(&base).await;
    // Each address names itself, since a client compares the two.
    for address in ["", "/mcp"] {
        let url = format!("{at}{address}");
        let none = post_to(&url, None, None, tool("list_projects")).await;
        assert_eq!(none.status(), 401);
        let how = none.headers()["www-authenticate"].to_str().unwrap().to_string();
        let path = format!("/.well-known/oauth-protected-resource{address}");
        assert!(how.contains(&format!("resource_metadata=\"{ORIGIN}{path}\"")), "{how}");
        let said: Value = none.json().await.unwrap();
        assert!(said["error_description"].as_str().unwrap().contains(&format!("GET {ORIGIN}{address} says")), "{said}");
        let meta: Value = reqwest::get(format!("http://{at}{path}")).await.unwrap().json().await.unwrap();
        assert_eq!(meta["resource"], format!("{ORIGIN}{address}"));
        assert_eq!(meta["authorization_servers"], json!([format!("{base}/api/auth")]));

        assert_eq!(post_to(&url, Some("dma_a"), Some("https://evil.example"), tool("x")).await.status(), 403);
        // Never a question to the site: it isn't one of ours.
        assert_eq!(post_to(&url, Some("sk-other"), None, tool("x")).await.status(), 401);
    }
    assert_eq!(state.asked.load(std::sync::atomic::Ordering::Relaxed), 0);

    *state.session.lock().unwrap() = (401, json!({}));
    let http = reqwest::Client::new();
    for n in 0..BAD_TOKENS + 5 {
        let status = http.post(format!("http://{at}/mcp")).bearer_auth(format!("dma_{n}")).json(&tool("x")).send().await.unwrap().status();
        assert!(status == 401 || status == 429);
    }
    assert_eq!(post(&at, Some("dma_last"), None, tool("x")).await.status(), 429);
    assert!(state.asked.load(std::sync::atomic::Ordering::Relaxed) <= BAD_TOKENS);
}

#[tokio::test]
async fn a_shared_address_outlasts_its_neighbours_dead_tokens() {
    let (base, state) = site().await;
    let (at, _) = service(&base).await;
    let good = state.session.lock().unwrap().clone();
    *state.session.lock().unwrap() = (401, json!({}));
    let http = reqwest::Client::new();
    for n in 0..200 {
        let answer = http.post(format!("http://{at}/mcp")).bearer_auth(format!("dma_{n}")).json(&tool("x")).send().await.unwrap();
        assert_eq!(answer.status(), 401);
    }
    *state.session.lock().unwrap() = good;
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
    assert_eq!(post(&at, Some("dma_good"), None, hello).await.status(), 200);
}

/// A service that asks the site again at once, with one server on its line
/// that says when a call reaches it and answers only when told to.
struct Holding {
    at: String,
    state: Arc<Site_>,
    line: WebSocketStream<TcpStream>,
}

impl Holding {
    async fn new() -> Holding {
        let (base, state) = site().await;
        let mut site = Site::new(base, "secret".into());
        site.fresh = Duration::from_millis(50);
        let (at, service) = serve(Service::new(ORIGIN.into(), site)).await;
        let line = dial_in(&at, &ticket(&state, json!({}))).await.unwrap();
        assert!(service.lines.wait_for("s1", Duration::from_secs(5)).await);
        Holding { at, state, line }
    }

    /// Makes a call and comes back once the server has it.
    async fn call(&mut self, body: Value) -> (tokio::task::JoinHandle<reqwest::Response>, u64) {
        let at = self.at.clone();
        let call = tokio::spawn(async move { post(&at, Some("dma_a"), None, body).await });
        loop {
            let Message::Text(text) = self.line.next().await.unwrap().unwrap() else { continue };
            let Ask::Call { id, .. } = serde_json::from_str(&text).unwrap() else { continue };
            return (call, id);
        }
    }

    async fn answer(&mut self, id: u64) {
        let tell = Tell::Answer { id, reply: Reply::Ok(json!({ "said": "secret" })) };
        self.line.send(Message::Text(serde_json::to_string(&tell).unwrap().into())).await.unwrap();
    }

    fn says(&self, status: u16, session: Value) {
        *self.state.session.lock().unwrap() = (status, session);
    }
}

fn wait() -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "wait_for_session", "arguments": { "session_id": "a1" } } })
}

fn terminal_wait() -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "use_terminal", "arguments": { "session_id": "a1", "action": "wait" } } })
}

async fn soon(call: tokio::task::JoinHandle<reqwest::Response>) -> reqwest::Response {
    tokio::time::timeout(Duration::from_secs(20), call).await.expect("the wait never ended").unwrap()
}

#[tokio::test]
async fn a_wait_ends_when_its_assistant_is_signed_out() {
    let mut world = Holding::new().await;
    let (waiting, _) = world.call(wait()).await;
    world.says(401, json!({}));
    let ended = soon(waiting).await;
    let fresh = post(&world.at, Some("dma_a"), None, wait()).await;
    assert_eq!((ended.status().as_u16(), fresh.status().as_u16()), (401, 401));
    assert_eq!(ended.headers()["www-authenticate"], fresh.headers()["www-authenticate"]);
    assert_eq!(ended.text().await.unwrap(), fresh.text().await.unwrap());
}

#[tokio::test]
async fn a_wait_ends_when_its_access_no_longer_covers_it() {
    let row = |id: &str| json!({ "id": id, "name": id, "org": "Home", "seenAt": null, "permit": "p" });
    let now = |access: &str, servers: Vec<Value>| json!({ "access": access, "servers": servers, "permitFor": 60 });
    for (body, left, why) in [
        (wait(), now("full", vec![]), "reaches no server"),
        (wait(), now("full", vec![row("s2")]), "s2"),
        (terminal_wait(), now("read", vec![row("s1")]), "read-only"),
    ] {
        let mut world = Holding::new().await;
        let (waiting, _) = world.call(body.clone()).await;
        world.says(200, left);
        let ended: Value = soon(waiting).await.json().await.unwrap();
        let fresh: Value = post(&world.at, Some("dma_a"), None, body).await.json().await.unwrap();
        assert_eq!(ended, fresh);
        assert_eq!(ended["result"]["isError"], true);
        assert!(ended.to_string().contains(why), "{ended}");
    }
}

#[tokio::test]
async fn a_wait_goes_on_while_its_access_stands() {
    let mut world = Holding::new().await;
    let read = json!({ "access": "read", "servers": [{ "id": "s1", "name": "Mac", "org": "Home", "seenAt": null, "permit": "p" }], "permitFor": 60 });
    // Down to reading, which a wait is, and then the site can't be asked.
    for (status, session) in [(200, read), (503, json!({}))] {
        let (waiting, id) = world.call(wait()).await;
        world.says(status, session);
        tokio::time::sleep(Duration::from_millis(2500)).await;
        assert!(!waiting.is_finished());
        world.answer(id).await;
        let answer: Value = soon(waiting).await.json().await.unwrap();
        assert_eq!(answer["result"]["structuredContent"]["said"], "secret", "{answer}");
    }
}

#[tokio::test]
async fn the_rest_of_a_batch_runs_under_the_access_left() {
    let mut world = Holding::new().await;
    let start = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "start_session", "arguments": { "prompt": "hi" } } });
    let (batch, id) = world.call(json!([wait(), start])).await;
    // Down to reading, which the wait may go on with and the start may not.
    let read = json!({ "access": "read", "servers": [{ "id": "s1", "name": "Mac", "org": "Home", "seenAt": null, "permit": "p" }], "permitFor": 60 });
    world.says(200, read);
    tokio::time::sleep(Duration::from_millis(200)).await;
    world.answer(id).await;
    let answers: Value = soon(batch).await.json().await.unwrap();
    assert_eq!(answers[0]["result"]["structuredContent"]["said"], "secret", "{answers}");
    assert!(answers[1].to_string().contains("read-only"), "{answers}");
}

#[tokio::test]
async fn a_call_that_changes_something_is_never_cut_off() {
    let mut world = Holding::new().await;
    let good = world.state.session.lock().unwrap().1.clone();
    let start = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "start_session", "arguments": { "prompt": "hi" } } });
    let (starting, id) = world.call(start.clone()).await;
    world.says(401, json!({}));
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(!starting.is_finished());
    world.answer(id).await;
    assert_eq!(soon(starting).await.status(), 200);

    // In a batch its answer comes back beside the wait's refusal, and what is
    // left of the batch isn't sent.
    world.says(200, good);
    let (batch, id) = world.call(json!([start, wait(), start])).await;
    world.answer(id).await;
    let mut line = world.line;
    while !matches!(line.next().await.unwrap().unwrap(), Message::Text(_)) {}
    *world.state.session.lock().unwrap() = (401, json!({}));
    let answers = soon(batch).await;
    assert_eq!(answers.status(), 200);
    let answers: Value = answers.json().await.unwrap();
    assert_eq!(answers[0]["result"]["structuredContent"]["said"], "secret", "{answers}");
    assert_eq!((&answers[1]["result"]["isError"], &answers[2]["result"]["isError"]), (&json!(true), &json!(true)), "{answers}");
}

#[tokio::test]
async fn the_site_being_down_is_not_a_sign_out() {
    let (base, state) = site().await;
    let (at, _) = service(&base).await;
    *state.session.lock().unwrap() = (503, json!({}));
    assert_eq!(post(&at, Some("dma_a"), None, tool("list_projects")).await.status(), 503);
    // A secret of ours that is wrong is ours to mend, not a sign-in's end.
    *state.session.lock().unwrap() = (403, json!({}));
    assert_eq!(post(&at, Some("dma_b"), None, tool("list_projects")).await.status(), 503);
}

#[tokio::test]
async fn both_addresses_answer_alike() {
    let (base, _) = site().await;
    let (at, _) = service(&base).await;
    let http = reqwest::Client::new();
    for address in ["", "/", "/mcp"] {
        let url = format!("http://{at}{address}");
        let get = |accept: &'static str| http.get(&url).header("accept", accept).send();
        let guide = get("*/*").await.unwrap().text().await.unwrap();
        assert!(guide.contains(&format!("{base}/api/mcp/device")));
        assert!(guide.contains(&format!("remote MCP server: {ORIGIN}{}\n", address.trim_end_matches('/'))), "{guide}");
        assert!(!get("text/html").await.unwrap().text().await.unwrap().contains("/api/mcp/device"));
        assert_eq!(get("text/event-stream").await.unwrap().status(), 405);
        assert_eq!(http.get(&url).bearer_auth("dma_a").send().await.unwrap().status(), 405);
        let delete = http.delete(&url).send().await.unwrap();
        assert_eq!((delete.status().as_u16(), &delete.headers()["allow"]), (405, &"POST".parse().unwrap()));

        let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } });
        let answer: Value = http.post(&url).bearer_auth("dma_a").json(&hello).send().await.unwrap().json().await.unwrap();
        assert_eq!(answer["result"]["protocolVersion"], "2025-11-25", "{answer}");
    }
    let status = |path: &str| http.get(format!("http://{at}{path}")).send();
    assert_eq!(status("/health").await.unwrap().text().await.unwrap(), "ok");
    assert_eq!(status(wire::PATH).await.unwrap().status(), 426);
    for path in ["/other", "/mcp/", "/.well-known/oauth-protected-resource/other", "/.well-known/oauth-authorization-server"] {
        assert_eq!(status(path).await.unwrap().status(), 404, "{path}");
    }
}

#[tokio::test]
async fn a_full_service_turns_new_servers_away_and_keeps_its_own() {
    let (base, state) = site().await;
    let mut small = Service::new(ORIGIN.into(), Site::new(base, "secret".into()));
    small.most = 1;
    let (at, service) = serve(small).await;
    let _line = dial_in(&at, &ticket(&state, json!({}))).await.unwrap();
    assert!(service.lines.wait_for("s1", Duration::from_secs(5)).await);
    assert_eq!(dial_in(&at, &ticket(&state, json!({ "sub": "s2" }))).await.err(), Some(503));
    assert!(dial_in(&at, &ticket(&state, json!({}))).await.is_ok());
}

#[test]
fn origin_ok_matches_the_host_and_not_a_prefix() {
    let own = "https://mcp.drayhq.com";
    for good in ["http://localhost", "http://localhost:3000", "http://127.0.0.1:1", "http://[::1]:5173", own, "https://claude.ai"] {
        assert!(super::origin_ok(good, own), "{good}");
    }
    for bad in [
        "http://localhost:1@evil.example",
        "http://localhost.evil.example",
        "http://127.0.0.1.evil.example",
        "https://evil.example",
        "http://localhost@evil.example/",
    ] {
        assert!(!super::origin_ok(bad, own), "{bad} passed");
    }
}

/// The service as it is run in public, over TLS, on every address of this
/// machine; its certificate is nobody's, which [`https`] lets pass.
async fn public(service: Service, at_once: usize, arriving: usize) -> (u16, Arc<Service>) {
    let service = Arc::new(service);
    let listener = std::net::TcpListener::bind("[::]:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec!["mcp.example".to_string()]).unwrap().self_signed(&key).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().to_vec().into()], rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into())
        .unwrap();
    let slot = Slot::default();
    *slot.write().unwrap() = Some(tokio_rustls::TlsAcceptor::from(Arc::new(config)));
    tokio::spawn(listen_within(TcpListener::from_std(listener).unwrap(), service.clone(), Some(slot), at_once, arriving));
    (port, service)
}

fn https() -> reqwest::Client {
    reqwest::Client::builder().tls_danger_accept_invalid_certs(true).timeout(Duration::from_secs(5)).build().unwrap()
}

/// One server on the line, answering its first `n` calls once it has them all.
async fn answers_together(service: &Arc<Service>, port: u16, ticket: String, n: usize) -> tokio::task::JoinHandle<()> {
    let accept = https();
    let dialled = accept
        .get(format!("https://127.0.0.1:{port}{}", wire::PATH))
        .bearer_auth(ticket)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .send()
        .await
        .unwrap();
    assert_eq!(dialled.status(), 101);
    let mut line = WebSocketStream::from_raw_socket(dialled.upgrade().await.unwrap(), Role::Client, None).await;
    assert!(service.lines.wait_for("s1", Duration::from_secs(5)).await);
    tokio::spawn(async move {
        let mut ids = Vec::new();
        while ids.len() < n {
            let Message::Text(text) = line.next().await.unwrap().unwrap() else { continue };
            if let Ask::Call { id, .. } = serde_json::from_str(&text).unwrap() {
                ids.push(id);
            }
        }
        for id in ids {
            let tell = Tell::Answer { id, reply: Reply::Ok(json!({ "projects": [] })) };
            line.send(Message::Text(serde_json::to_string(&tell).unwrap().into())).await.unwrap();
        }
        std::future::pending::<()>().await;
    })
}

/// Every one is under way before the first is answered.
async fn call_at_once(port: u16, n: usize) -> usize {
    let http = https();
    let mut calls = tokio::task::JoinSet::new();
    for person in 0..n {
        let call = http.post(format!("https://127.0.0.1:{port}/mcp")).bearer_auth(format!("dma_{person}")).json(&tool("list_projects"));
        calls.spawn(async move { call.timeout(Duration::from_secs(30)).send().await.is_ok_and(|a| a.status() == 200) });
    }
    calls.join_all().await.into_iter().filter(|ok| *ok).count()
}

#[tokio::test]
async fn five_hundred_people_on_one_address_are_answered_at_once() {
    let (base, state) = site().await;
    let (port, service) = public(Service::new(ORIGIN.into(), Site::new(base, "secret".into())), AT_ONCE, ARRIVING).await;
    let line = answers_together(&service, port, ticket(&state, json!({})), 500).await;
    assert_eq!(call_at_once(port, 500).await, 500);
    line.abort();
}

#[tokio::test]
async fn a_signed_in_call_leaves_the_addresss_count() {
    let (base, state) = site().await;
    let (port, service) = public(Service::new(ORIGIN.into(), Site::new(base, "secret".into())), 100, 4).await;
    let line = answers_together(&service, port, ticket(&state, json!({})), 20).await;
    let http = https();
    let mut calls = tokio::task::JoinSet::new();
    for person in 0..20 {
        let call = http.post(format!("https://127.0.0.1:{port}/mcp")).bearer_auth(format!("dma_{person}")).json(&tool("list_projects"));
        calls.spawn(async move { call.send().await.unwrap().status().as_u16() });
        // Signed in before the next arrives.
        while state.asked.load(std::sync::atomic::Ordering::Relaxed) <= person {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(calls.join_all().await, [200; 20]);
    line.abort();
}

#[tokio::test]
async fn one_address_arriving_leaves_room_for_another() {
    let insecure = |port| async move {
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Anyone))
            .with_no_client_auth();
        let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        tokio_rustls::TlsConnector::from(Arc::new(config)).connect("mcp.example".try_into().unwrap(), tcp).await.ok()
    };
    // Before TLS, before a request, and after one that signs nobody in.
    for stage in ["tcp", "tls", "health"] {
        let (base, _) = site().await;
        let (port, _) = public(Service::new(ORIGIN.into(), Site::new(base, "secret".into())), 20, 8).await;
        let (mut tcp, mut tls) = (Vec::new(), Vec::new());
        for _ in 0..20 {
            if stage == "tcp" {
                tcp.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
                continue;
            }
            let Ok(Some(mut stream)) = tokio::time::timeout(Duration::from_secs(2), insecure(port)).await else { continue };
            if stage == "health" {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                stream.write_all(b"GET /health HTTP/1.1\r\nhost: mcp.example\r\n\r\n").await.unwrap();
                assert!(stream.read(&mut [0; 1024]).await.unwrap() > 0);
            }
            tls.push(stream);
        }
        let other = https().get(format!("https://[::1]:{port}/health")).send().await;
        assert!(other.is_ok_and(|a| a.status() == 200), "{stage}");
        if stage != "tcp" {
            assert_eq!(tls.len(), 8, "{stage}");
        }
        drop((tcp, tls));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(https().get(format!("https://127.0.0.1:{port}/health")).send().await.is_ok(), "given back: {stage}");
    }
}

/// Takes any certificate, as only a test may.
#[derive(Debug)]
struct Anyone;

impl rustls::client::danger::ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

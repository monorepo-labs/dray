//! The service stopped while a call runs, as each deploy does.
#![cfg(unix)]

use std::{process::Stdio, sync::Arc, time::Duration};

use dray_mcp::{jwt::Signer, wire};
use futures_util::StreamExt;
use http_body_util::Full;
use hyper::{body::Bytes, Request, Response};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// The site: anyone is a person with the one server `s1`.
async fn site(listener: TcpListener, signer: Arc<Signer>) {
    while let Ok((stream, _)) = listener.accept().await {
        let signer = signer.clone();
        let answer = hyper::service::service_fn(move |req: Request<hyper::body::Incoming>| {
            let body = match req.uri().path() {
                "/api/auth/jwks" => signer.jwks(),
                _ => json!({ "access": "full", "permitFor": 60, "servers": [{ "id": "s1", "name": "Mac", "org": "Home", "seenAt": null, "permit": "p" }] }),
            };
            async move { Ok::<_, hyper::Error>(Response::new(Full::new(Bytes::from(body.to_string())))) }
        });
        tokio::spawn(hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(stream), answer));
    }
}

#[tokio::test]
async fn a_call_under_way_at_a_deploy_is_told_it_may_have_gone_through() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let signer = Arc::new(Signer::new());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site_at = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(site(listener, signer.clone()));

    let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
    let origin = format!("http://{free}");
    let mut service = tokio::process::Command::new(env!("CARGO_BIN_EXE_dray-mcp"))
        .env("DRAY_SITE", site_at)
        .env("MCP_SERVICE_SECRET", "secret")
        .env("MCP_ORIGIN", &origin)
        .env("DRAY_MCP_LISTEN", free.to_string())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    let claims = json!({ "use": "mcp-link", "sub": "s1", "aud": origin, "exp": chrono::Utc::now().timestamp() + 600 });
    let bearer = format!("Bearer {}", signer.sign(&claims));
    let mut line = None;
    for _ in 0..100 {
        let mut request = format!("ws://{free}{}", wire::PATH).into_client_request().unwrap();
        request.headers_mut().insert("authorization", bearer.parse().unwrap());
        if let Ok((ws, _)) = tokio_tungstenite::connect_async(request).await {
            line = Some(ws);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut line = line.expect("a line to the service");

    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "start_session", "arguments": { "no_project": true, "prompt": "hi" } } });
    let sent = reqwest::Client::new().post(format!("{origin}/mcp")).bearer_auth("dma_someone").json(&call).send();
    let asked = tokio::spawn(sent);
    // On the server and never answered: the deploy lands first.
    let ask = tokio::time::timeout(Duration::from_secs(5), line.next()).await.expect("the call reached the server");
    assert!(ask.unwrap().unwrap().to_text().unwrap().contains("start_session"));
    let pid = service.id().unwrap().to_string();
    assert!(std::process::Command::new("kill").args(["-TERM", &pid]).status().unwrap().success());

    let answer: Value = asked.await.unwrap().expect("an answer, not a cut connection").json().await.unwrap();
    let said = answer["result"]["content"][0]["text"].as_str().unwrap_or_default();
    assert!(said.contains("may have gone through"), "{answer}");
    // Well inside the unit's TimeoutStopSec.
    assert!(tokio::time::timeout(Duration::from_secs(3), service.wait()).await.expect("stopped in time").unwrap().success());
}

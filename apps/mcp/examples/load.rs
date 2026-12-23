//! How many servers' lines and calls at once a service takes. This stands in
//! for the site, every server and every assistant, so no database and no real
//! account is near it: point the service's `DRAY_SITE` here first, over an SSH
//! tunnel for one on a box (`ssh -R 3100:127.0.0.1:3100`).
//!
//!   cargo run --release --example load -- https://mcp.drayhq.com 500,1000,2000 50,100 [seconds a step]
//!
//! Opens lines up to each count in turn, and at each runs each number of
//! callers, one call after another. Stops at the first step where more than
//! 2% fail, and after 110 seconds whatever happens.

use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use dray_mcp::{
    jwt::Signer,
    wire::{self, Ask, Reply, Tell},
};
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::{body::Bytes, Request, Response};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig, Message};

const LIMIT: Duration = Duration::from_secs(110);
/// Lines being opened at once.
const DIALLING: usize = 100;

static OPEN: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct Wrong(Mutex<BTreeMap<String, usize>>);

impl Wrong {
    fn add(&self, what: impl Into<String>) {
        *self.0.lock().unwrap().entry(what.into()).or_default() += 1;
    }

    fn take(&self) -> BTreeMap<String, usize> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

/// The site: any `dma_load-<n>` is a person with the one server `s<n>`.
async fn site(signer: Arc<Signer>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3100").await.expect("port 3100");
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let signer = signer.clone();
        let answer = hyper::service::service_fn(move |req: Request<hyper::body::Incoming>| {
            let signer = signer.clone();
            async move {
                let body = if req.uri().path() == "/api/auth/jwks" {
                    signer.jwks()
                } else {
                    let asked: Value = serde_json::from_slice(&req.into_body().collect().await?.to_bytes()).unwrap_or_default();
                    let n = asked["token"].as_str().and_then(|t| t.strip_prefix("dma_load-")).unwrap_or("0").to_string();
                    let server = json!({ "id": format!("s{n}"), "name": "Mac", "org": "Home", "seenAt": null, "permit": "p" });
                    json!({ "access": "full", "servers": [server], "permitFor": 60 })
                };
                let mut answer = Response::new(Full::new(Bytes::from(body.to_string())));
                answer.headers_mut().insert("content-type", "application/json".parse().unwrap());
                Ok::<_, hyper::Error>(answer)
            }
        });
        tokio::spawn(hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(stream), answer));
    }
}

/// One server: dials in, answers every call with about 4 KB, pings.
async fn line(origin: String, n: usize, signer: Arc<Signer>, wrong: Arc<Wrong>, opened: tokio::sync::OwnedSemaphorePermit) {
    let claims = json!({ "use": "mcp-link", "sub": format!("s{n}"), "aud": origin, "exp": chrono::Utc::now().timestamp() + 600 });
    let mut request = format!("{}{}", origin.replacen("http", "ws", 1), wire::PATH).into_client_request().unwrap();
    request.headers_mut().insert("authorization", format!("Bearer {}", signer.sign(&claims)).parse().unwrap());
    let small = WebSocketConfig::default().read_buffer_size(4096);
    let dial = tokio_tungstenite::connect_async_with_config(request, Some(small), false);
    let dial = tokio::time::timeout(Duration::from_secs(15), dial).await;
    drop(opened);
    let mut ws = match dial {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => return wrong.add(format!("dial: {e}")),
        Err(_) => return wrong.add("dial: 15s"),
    };
    OPEN.fetch_add(1, Ordering::Relaxed);
    let text = "x".repeat(4096);
    let mut beat = tokio::time::interval(wire::HEARTBEAT);
    loop {
        tokio::select! {
            _ = beat.tick() => if ws.send(Message::Ping(Bytes::new())).await.is_err() { break },
            message = ws.next() => match message {
                Some(Ok(Message::Text(ask))) => {
                    let (Ok(Ask::Call { id, .. }) | Ok(Ask::Find { id, .. })) = serde_json::from_str(&ask) else { continue };
                    let tell = Tell::Answer { id, reply: Reply::Ok(json!({ "projects": [], "text": text })) };
                    if ws.send(Message::Text(serde_json::to_string(&tell).unwrap().into())).await.is_err() { break }
                }
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    }
    OPEN.fetch_sub(1, Ordering::Relaxed);
    wrong.add("line dropped");
}

/// `callers` assistants, each asking its own server over and over.
async fn calls(origin: &str, http: &reqwest::Client, callers: usize, lines: usize, length: Duration, wrong: &Arc<Wrong>) -> Vec<Duration> {
    let until = Instant::now() + length;
    let tasks = (0..callers).map(|n| {
        let (http, url, wrong) = (http.clone(), format!("{origin}/mcp"), wrong.clone());
        tokio::spawn(async move {
            let mut took = Vec::new();
            let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_projects", "arguments": {} } });
            while Instant::now() < until {
                let began = Instant::now();
                let sent = http.post(&url).bearer_auth(format!("dma_load-{}", n * lines / callers)).json(&call).send().await;
                match sent {
                    Ok(answer) if answer.status().is_success() => match answer.json::<Value>().await {
                        Ok(body) if body["result"]["structuredContent"]["text"].is_string() => took.push(began.elapsed()),
                        Ok(body) => wrong.add(format!("call: {}", body["result"]["content"][0]["text"].as_str().unwrap_or("?"))),
                        Err(_) => wrong.add("call: cut short"),
                    },
                    Ok(answer) => wrong.add(format!("call: {}", answer.status())),
                    Err(e) => wrong.add(format!("call: {}", if e.is_timeout() { "15s" } else { "no connection" })),
                }
            }
            took
        })
    });
    let mut all: Vec<Duration> = futures_util::future::join_all(tasks).await.into_iter().flatten().flatten().collect();
    all.sort();
    all
}

#[tokio::main]
async fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [origin, steps, callers, rest @ ..] = args.as_slice() else {
        eprintln!("load <origin> <lines,…> <callers,…> [seconds a step]");
        std::process::exit(2)
    };
    let list = |s: &str| s.split(',').map(|n| n.parse::<usize>().expect("a number")).collect::<Vec<_>>();
    let length = Duration::from_secs(rest.first().map_or(5, |s| s.parse().expect("seconds")));
    let signer = Arc::new(Signer::new());
    tokio::spawn(site(signer.clone()));
    tokio::spawn(async {
        tokio::time::sleep(LIMIT).await;
        println!("stopped: {}s are up", LIMIT.as_secs());
        std::process::exit(0)
    });
    let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).pool_max_idle_per_host(usize::MAX).build().unwrap();
    let wrong = Arc::new(Wrong::default());
    let dialling = Arc::new(tokio::sync::Semaphore::new(DIALLING));
    let mut asked = 0;
    for lines in list(steps) {
        let began = Instant::now();
        while asked < lines {
            let turn = dialling.clone().acquire_owned().await.unwrap();
            tokio::spawn(line(origin.clone(), asked, signer.clone(), wrong.clone(), turn));
            asked += 1;
        }
        let _all = dialling.acquire_many(DIALLING as u32).await.unwrap();
        drop(_all);
        let failed = wrong.take();
        println!("{} lines open of {lines}, {:.1}s {failed:?}", OPEN.load(Ordering::Relaxed), began.elapsed().as_secs_f32());
        if failed.values().sum::<usize>() * 50 > lines {
            break;
        }
        let mut broke = false;
        for callers in list(callers) {
            let took = calls(origin, &http, callers, lines, length, &wrong).await;
            let failed = wrong.take();
            let at = |p: usize| took.get(took.len() * p / 100).map_or(0, |d| d.as_millis());
            println!(
                "  {callers} callers: {:.0} calls/s, half within {} ms, 95% {} ms, 99% {} ms {failed:?}",
                took.len() as f32 / length.as_secs_f32(), at(50), at(95), at(99),
            );
            broke = failed.values().sum::<usize>() * 50 > took.len();
            if broke {
                break;
            }
        }
        if broke {
            break;
        }
    }
    println!("{} lines still open at the end", OPEN.load(Ordering::Relaxed));
}

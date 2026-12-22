//! Port 80: ACME's HTTP-01 answers while an order waits on them, and a
//! redirect to https for anything else. The CA fetches
//! `http://<name>/.well-known/acme-challenge/<token>` for whatever name it is
//! validating, servers' and the relay's own alike.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

use crate::issuer::Challenges;
use crate::{log, visitor::read_head, Relay};

const PREFIX: &str = "GET /.well-known/acme-challenge/";

/// Port 80 for the life of the process: HTTP-01 answers, the health check, redirects.
pub async fn listen(relay: Arc<Relay>, listener: TcpListener, challenges: Challenges) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else { continue };
        let (relay, challenges) = (relay.clone(), challenges.clone());
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(10), answer(stream, &relay, &challenges, &peer.to_string())).await;
        });
    }
}

async fn answer(mut stream: TcpStream, relay: &Relay, challenges: &Challenges, peer: &str) -> Option<()> {
    let head = read_head(&mut stream).await?;
    let text = String::from_utf8_lossy(&head);
    let line = text.lines().next().unwrap_or_default();
    let (status, body, location) = if let Some(rest) = line.strip_prefix(PREFIX) {
        let token = rest.split(' ').next().unwrap_or_default();
        match challenges.answer(token) {
            Some(key_authorization) => {
                log!("acme.challenge_answered", peer = peer);
                ("200 OK", key_authorization, None)
            }
            None => ("404 Not Found", "unknown challenge".to_string(), None),
        }
    } else if line.starts_with("GET /healthz ") {
        ("200 OK", "ok".to_string(), None)
    } else {
        let host = text
            .lines()
            .find_map(|l| l.strip_prefix("Host:").or_else(|| l.strip_prefix("host:")))
            .map(|h| h.trim().split(':').next().unwrap_or_default().to_string())
            .filter(|h| h == &relay.zone || dray_relay::server_of(h, &relay.zone).is_some())
            .unwrap_or_else(|| relay.zone.clone());
        let path = line.split(' ').nth(1).unwrap_or("/");
        ("301 Moved Permanently", String::new(), Some(format!("https://{host}{path}")))
    };
    let location = location.map(|l| format!("location: {l}\r\n")).unwrap_or_default();
    let reply = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/plain\r\ncontent-length: {}\r\n{location}connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(reply.as_bytes()).await.ok()?;
    let _ = stream.shutdown().await;
    Some(())
}

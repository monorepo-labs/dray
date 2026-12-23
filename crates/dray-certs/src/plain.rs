//! Port 80: ACME's HTTP-01 answers while an order waits on them, and a
//! redirect to https for anything else. The CA fetches
//! `http://<name>/.well-known/acme-challenge/<token>` for whatever name it is
//! validating.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use crate::{log, Challenges};

const PREFIX: &str = "GET /.well-known/acme-challenge/";
const HEAD_LIMIT: usize = 16 * 1024;
const AT_ONCE: usize = 1024;

/// Port 80 for the life of the process: HTTP-01 answers, the health check,
/// redirects. `host` picks where a redirect goes, given the `Host` asked for.
pub async fn listen<H>(listener: TcpListener, challenges: Challenges, host: H)
where
    H: Fn(Option<&str>) -> String + Clone + Send + Sync + 'static,
{
    let room = Arc::new(Semaphore::new(AT_ONCE));
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            // Out of file handles, say: the next try is no better at once.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(turn) = room.clone().try_acquire_owned() else { continue };
        let (challenges, host) = (challenges.clone(), host.clone());
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(10), answer(stream, &challenges, &host, &peer.to_string())).await;
            drop(turn);
        });
    }
}

async fn answer(mut stream: TcpStream, challenges: &Challenges, host: &impl Fn(Option<&str>) -> String, peer: &str) -> Option<()> {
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
        let asked = text
            .lines()
            .find_map(|l| l.strip_prefix("Host:").or_else(|| l.strip_prefix("host:")))
            .map(|h| h.trim().split(':').next().unwrap_or_default());
        let host = host(asked);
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

/// A request's head, or `None` past [`HEAD_LIMIT`] or a close.
async fn read_head(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(1024);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() > HEAD_LIMIT || stream.read_buf(&mut head).await.ok()? == 0 {
            return None;
        }
    }
    Some(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(at: std::net::SocketAddr, path: &str, host: &str) -> String {
        let mut stream = TcpStream::connect(at).await.unwrap();
        stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()).await.unwrap();
        let mut said = String::new();
        stream.read_to_string(&mut said).await.unwrap();
        said
    }

    #[tokio::test]
    async fn it_answers_a_challenge_and_sends_the_rest_to_https() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let challenges = Challenges::default();
        challenges.map().insert("token".into(), "token.thumb".into());
        tokio::spawn(listen(listener, challenges, |_: Option<&str>| "mcp.example".into()));

        assert!(get(at, "/.well-known/acme-challenge/token", "mcp.example").await.ends_with("\r\n\r\ntoken.thumb"));
        assert!(get(at, "/.well-known/acme-challenge/other", "mcp.example").await.starts_with("HTTP/1.1 404"));
        let sent = get(at, "/mcp", "evil.example").await;
        assert!(sent.starts_with("HTTP/1.1 301") && sent.contains("location: https://mcp.example/mcp\r\n"), "{sent}");
    }
}

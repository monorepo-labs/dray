//! Port 80: ACME's HTTP-01 answers while an order waits on them, and a
//! redirect to https for anything else. The CA fetches
//! `http://<name>/.well-known/acme-challenge/<token>` for whatever name it is
//! validating.

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::{log, Challenges};

const PREFIX: &str = "GET /.well-known/acme-challenge/";
/// The most a request's head may hold.
const HEAD_LIMIT: usize = 16 * 1024;

/// Port 80 for the life of the process: HTTP-01 answers, the health check,
/// redirects. `host` picks where a redirect goes, given the `Host` asked for.
pub async fn listen<H>(listener: TcpListener, challenges: Challenges, host: H)
where
    H: Fn(Option<&str>) -> String + Clone + Send + Sync + 'static,
{
    loop {
        let Ok((stream, peer)) = listener.accept().await else { continue };
        let (challenges, host) = (challenges.clone(), host.clone());
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(10), answer(stream, &challenges, &host, &peer.to_string())).await;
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

/// An HTTP request head, through its blank line, or `None` past
/// 16 KiB or a close. Read whole so the path can be routed on, then replayed to
/// whatever comes after.
pub async fn read_head<S: AsyncRead + Unpin>(stream: &mut S) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(1024);
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() > HEAD_LIMIT {
            return None;
        }
        let n = stream.read(&mut buf).await.ok()?;
        if n == 0 {
            return None;
        }
        head.extend_from_slice(&buf[..n]);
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

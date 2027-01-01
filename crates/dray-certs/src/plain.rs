//! Port 80: ACME's HTTP-01 answers while an order waits on them, and a
//! redirect to https for anything else. The CA fetches
//! `http://<name>/.well-known/acme-challenge/<token>` for whatever name it is
//! validating.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use crate::{ip_key, log, Challenges, Counts};

const PREFIX: &str = "GET /.well-known/acme-challenge/";
/// The most a request's head may hold.
const HEAD_LIMIT: usize = 16 * 1024;
/// Connections open at once, each at most a head and a task: ~80 MB in all.
const AT_ONCE: usize = 4096;
/// Connections one address may hold open. A CA checks from a few addresses,
/// and each of its requests is over in a round trip or two.
const PER_ADDRESS: usize = 64;

/// Port 80 for the life of the process: HTTP-01 answers, the health check,
/// redirects. `host` picks where a redirect goes, given the `Host` asked for.
pub async fn listen<H>(listener: TcpListener, challenges: Challenges, host: H)
where
    H: Fn(Option<&str>) -> String + Clone + Send + Sync + 'static,
{
    serve(listener, challenges, host, AT_ONCE, PER_ADDRESS).await
}

async fn serve<H>(listener: TcpListener, challenges: Challenges, host: H, at_once: usize, per_address: usize)
where
    H: Fn(Option<&str>) -> String + Clone + Send + Sync + 'static,
{
    let room = Arc::new(Semaphore::new(at_once));
    let addresses = Counts::new(per_address);
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            // Out of file handles, say: the next try is no better at once.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        // Past either cap it is dropped unanswered, so another address's
        // request never waits behind it.
        let Some(held) = addresses.hold(&ip_key(peer)) else { continue };
        let Ok(slot) = room.clone().try_acquire_owned() else { continue };
        let (challenges, host) = (challenges.clone(), host.clone());
        tokio::spawn(async move {
            let _held = (held, slot);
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

    /// Listens on every address of this machine, answering `token`.
    fn listening(at_once: usize, per_address: usize) -> u16 {
        let listener = std::net::TcpListener::bind("[::]:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let challenges = Challenges::default();
        challenges.map().insert("token".into(), "token.thumb".into());
        let listener = TcpListener::from_std(listener).unwrap();
        tokio::spawn(serve(listener, challenges, |_: Option<&str>| "mcp.example".into(), at_once, per_address));
        port
    }

    /// Connects `n` times, then answers the ones left open.
    async fn held(ip: &str, port: u16, n: usize) -> Vec<TcpStream> {
        let mut open = Vec::new();
        for _ in 0..n {
            open.push(TcpStream::connect((ip, port)).await.unwrap());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        open.retain(|stream| matches!(stream.try_read(&mut [0; 1]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
        open
    }

    #[tokio::test]
    async fn one_address_holds_its_share_and_a_challenge_from_another_is_answered() {
        let port = listening(AT_ONCE, PER_ADDRESS);
        let open = held("127.0.0.1", port, PER_ADDRESS + 20).await;
        assert_eq!(open.len(), PER_ADDRESS);
        let other = std::net::SocketAddr::new("::1".parse().unwrap(), port);
        assert!(get(other, "/.well-known/acme-challenge/token", "mcp.example").await.ends_with("token.thumb"));
        drop(open);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(held("127.0.0.1", port, 1).await.len(), 1, "a share given back is free again");
    }

    #[tokio::test]
    async fn every_address_together_stops_at_the_total() {
        let port = listening(10, 8);
        let one = held("127.0.0.1", port, 8).await;
        let two = held("::1", port, 8).await;
        assert_eq!((one.len(), two.len()), (8, 2));
    }

    /// The clock is paused and moves only while nothing runs, so it never
    /// reaches the deadline beside a listener that tries again at once.
    #[test]
    fn a_failed_accept_waits_before_the_next() {
        use std::io::Write;
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let real = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let near = std::net::TcpStream::connect(real.local_addr().unwrap()).unwrap();
            real.accept().unwrap().0.write_all(b"ready").unwrap();
            near.set_nonblocking(true).unwrap();
            // Connected, not listening: every accept on it fails.
            let broken = std::net::TcpListener::from(std::os::fd::OwnedFd::from(near));
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
            runtime.block_on(async move {
                tokio::spawn(listen(TcpListener::from_std(broken).unwrap(), Challenges::default(), |_: Option<&str>| String::new()));
                tokio::time::sleep(Duration::from_secs(5)).await;
            });
            done.send(()).unwrap();
        });
        assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok(), "it never waited");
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

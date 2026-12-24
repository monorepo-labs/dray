//! `mcp.drayhq.com`: one MCP address for every Dray server a person has. An
//! assistant's call comes in with the person's token, drayhq.com says which
//! servers it reaches ([`site`]), and it goes down the line that server holds
//! open ([`lines`]). Nothing that passes is written anywhere: no file, no
//! database, no log line about a call. See apps/desktop/MCP-PLAN.md.

mod guide;
mod health;
mod http;
mod lines;
mod protocol;
mod router;
mod site;
mod watch;

use std::{sync::Arc, time::Duration};

use tokio::net::{TcpListener, TcpSocket};

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().trim_end_matches('/').to_string()).filter(|v| !v.is_empty())
}

fn need(name: &str) -> String {
    setting(name).unwrap_or_else(|| {
        eprintln!("set {name}");
        std::process::exit(2)
    })
}

/// The name in an `https://` address, which is what a certificate is for.
fn host(origin: &str) -> Option<String> {
    let host = origin.strip_prefix("https://")?;
    Some(host.split(['/', ':']).next().unwrap_or_default().to_ascii_lowercase()).filter(|h| !h.is_empty())
}

fn port(name: &str, default: u16) -> u16 {
    setting(name).map_or(default, |v| {
        v.parse().unwrap_or_else(|_| {
            eprintln!("{name} isn't a port: {v}");
            std::process::exit(2)
        })
    })
}

/// Callers the kernel lets wait to be let in. The usual 128 is short of what a
/// restart brings, when every server dials back at once.
const WAITING: u32 = 4096;

async fn bind(address: impl tokio::net::ToSocketAddrs + std::fmt::Debug) -> TcpListener {
    let listening = async {
        let at = tokio::net::lookup_host(&address).await?.next().ok_or(std::io::ErrorKind::AddrNotAvailable)?;
        let socket = if at.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() }?;
        socket.set_reuseaddr(true)?;
        socket.bind(at)?;
        socket.listen(WAITING)
    };
    listening.await.unwrap_or_else(|e: std::io::Error| {
        eprintln!("can't listen on {address:?}: {e}");
        std::process::exit(1)
    })
}

/// Ports 443 and 80 under a certificate of this service's own, for `name`.
async fn public(name: String, service: Arc<http::Service>) {
    let state = std::path::PathBuf::from(need("STATE_DIRECTORY"));
    let slot = dray_certs::Slot::default();
    let challenges = dray_certs::Challenges::default();
    let https = bind(("::", port("HTTPS_PORT", 443))).await;
    let plain = bind(("::", port("HTTP_PORT", 80))).await;
    tokio::spawn(http::listen(https, service, Some(slot.clone())));
    tokio::spawn(dray_certs::listen(plain, challenges.clone(), {
        let name = name.clone();
        move |_: Option<&str>| name.clone()
    }));
    tokio::spawn(async move {
        // The account, kept on disk, is opened for each order: one opened at
        // start is never tried again where the CA was down just then.
        let issue = |csr: dray_certs::CertificateSigningRequest| {
            let (state, name, challenges) = (&state, &name, challenges.clone());
            async move {
                let acme = dray_certs::Acme::open(dray_certs::cas(true), state, setting("ACME_EMAIL"), challenges).await;
                acme.issue(name, csr.der()).await
            }
        };
        dray_certs::keep(&name, &state, "mcp", &slot, issue).await;
    });
}

#[tokio::main]
async fn main() {
    let version = env!("CARGO_PKG_VERSION");
    if std::env::args().nth(1).as_deref() == Some("--version") {
        return println!("dray-mcp {version}");
    }
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let site = site::Site::new(need("DRAY_SITE"), need("MCP_SERVICE_SECRET"));
    let service = Arc::new(http::Service::new(need("MCP_ORIGIN"), site));
    // An address to listen on means someone else ends TLS, or nobody does.
    match (setting("DRAY_MCP_LISTEN"), host(&service.origin)) {
        (None, Some(name)) => {
            println!("dray-mcp {version} for {}", service.origin);
            public(name, service.clone()).await;
        }
        (address, _) => {
            let address = address.unwrap_or_else(|| "127.0.0.1:48080".into());
            let listener = bind(address.as_str()).await;
            println!("dray-mcp {version} on {address}, for {}", service.origin);
            tokio::spawn(http::listen(listener, service.clone(), None));
        }
    }

    let mut minutes = 0u32;
    let mut minute = tokio::time::interval(Duration::from_secs(60));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("a signal handler");
    loop {
        tokio::select! {
            _ = minute.tick() => {
                service.forget_old();
                minutes += 1;
                if minutes % 60 == 0 {
                    if let Some(counts) = service.health.take() {
                        println!("errors in the last hour: {counts}");
                    }
                }
            }
            _ = term.recv() => break,
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    // Told what became of its call, an assistant checks before trying a change
    // again; hung up on, it just tries again.
    service.lines.close();
    tokio::time::sleep(Duration::from_secs(1)).await;
}

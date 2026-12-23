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

use std::{sync::Arc, time::Duration};

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().trim_end_matches('/').to_string()).filter(|v| !v.is_empty())
}

fn need(name: &str) -> String {
    setting(name).unwrap_or_else(|| {
        eprintln!("set {name}");
        std::process::exit(2)
    })
}

#[tokio::main]
async fn main() {
    let site = site::Site::new(need("DRAY_SITE"), need("MCP_SERVICE_SECRET"));
    let service = Arc::new(http::Service::new(need("MCP_ORIGIN"), site));
    let address = setting("DRAY_MCP_LISTEN").unwrap_or_else(|| "127.0.0.1:48080".into());
    let listener = match tokio::net::TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("can't listen on {address}: {e}");
            std::process::exit(1)
        }
    };
    println!("dray-mcp {} on {address}, for {}", env!("CARGO_PKG_VERSION"), service.origin);
    tokio::spawn(http::listen(listener, service.clone()));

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
            _ = term.recv() => return,
            _ = tokio::signal::ctrl_c() => return,
        }
    }
}

//! Whether this machine is offline, as the desktop app decides it
//! ([`crate::network`]).

use std::net::UdpSocket;

use dray_core::sink::Sink;
use serde_json::Value;

use crate::{Event, LOCAL, OnSignal, Signal, network};

/// Follows the network from here on, and says `network_changed` as it goes and comes back.
pub(crate) fn start(on_signal: OnSignal) {
    network::start(Sink::new(move |name, payload| {
        on_signal(Signal::Event(Event {
            server: LOCAL.into(),
            name: name.into(),
            payload,
        }))
    }));
    // The watch only hears changes. React's `navigator.onLine` covers a launch
    // with no network at all, and this asks the same thing.
    if !routed() {
        tokio::spawn(network::network_hint(false));
    }
}

/// Whether there is a way out. Connecting a UDP socket sends nothing.
fn routed() -> bool {
    [("0.0.0.0:0", "1.1.1.1:53"), ("[::]:0", "[2606:4700:4700::1111]:53")]
        .iter()
        .any(|(from, to)| UdpSocket::bind(from).and_then(|s| s.connect(to)).is_ok())
}

pub(crate) fn hinted(args: &Value) -> bool {
    args["online"].as_bool().unwrap_or(true)
}

/// The words a call to an unreachable server fails with, the core's own and
/// the network stack's under them.
const CONNECTION_FAILURE: [&str; 8] = [
    "lost the connection to",
    "is not connected",
    "could not reach",
    "error sending request",
    "dns error",
    "failed to lookup address",
    "network is unreachable",
    "error connecting to",
];

/// Whether a server failed to carry a call, as opposed to refusing it.
pub fn unreached(message: &str) -> bool {
    CONNECTION_FAILURE[..2].iter().any(|words| message.contains(words))
}

/// Whether `message` is a failure being offline explains, which the offline
/// line already says and an error banner would only repeat.
pub(crate) fn explained(offline: bool, message: &str) -> bool {
    let message = message.to_lowercase();
    offline && CONNECTION_FAILURE.iter().any(|words| message.contains(words))
}

#[cfg(test)]
mod tests {
    use super::explained;

    #[test]
    fn drops_connection_failures_only_while_offline() {
        assert!(!explained(false, "lost the connection to vps"));
        assert!(explained(true, "lost the connection to vps"));
        assert!(explained(true, "vps is not connected"));
        assert!(explained(true, "Could not reach ws://vps: IO error"));
        assert!(!explained(true, "Attach a project first."));
    }
}

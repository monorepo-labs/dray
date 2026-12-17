//! Tear model tests for the Dray relay. `tear test tear/relay/Cargo.toml`
//! builds this crate and runs every test it serves; `--test <id>` picks one.
//!
//! The relay is a binary crate, so its modules are compiled in here by path,
//! and its root (`Relay`, `Keys`) comes from its own main.rs through build.rs.

#![allow(dead_code, unused_imports, clippy::all)]

#[path = "../../../apps/relay/src/bridge.rs"]
mod bridge;
#[path = "../../../apps/relay/src/guard.rs"]
mod guard;
#[path = "../../../apps/relay/src/issuer.rs"]
mod issuer;
#[path = "../../../apps/relay/src/limits.rs"]
mod limits;
#[path = "../../../apps/relay/src/log.rs"]
mod log;
#[path = "../../../apps/relay/src/own.rs"]
mod own;
#[path = "../../../apps/relay/src/plain.rs"]
mod plain;
#[path = "../../../apps/relay/src/sni.rs"]
mod sni;
#[path = "../../../apps/relay/src/visitor.rs"]
mod visitor;

include!(concat!(env!("OUT_DIR"), "/relay_root.rs"));

mod pump;
mod relay_model;

fn main() {
    let tests: Vec<Box<dyn tear_host::ErasedTest>> = vec![Box::new(pump::PumpTest), Box::new(relay_model::RelayTest)];
    if let Err(err) = tear_host::serve_tests(tests) {
        eprintln!("relay tear host: {err}");
        std::process::exit(1);
    }
}

//! Tear model tests for BYO sandbox task machines: the app's real byo_boat
//! code (`dray_core::byo_boat`) against the app's own provider fake, with a
//! proxy between them that can take the provider away. `tear test
//! tear/byo-boat/Cargo.toml` builds and serves every test here.

mod machine;
mod machines_test;
mod provider;
mod proxy;
mod start_test;
mod world;

use dray_core::byo_boat::sandbox::Provider;
use tear_host::{serve_tests, ErasedTest};

fn main() {
    world::init();
    let mut tests: Vec<Box<dyn ErasedTest>> = Vec::new();
    for p in Provider::BUILT_IN {
        tests.push(Box::new(machines_test::MachinesTest { p }));
        tests.push(Box::new(start_test::StartTest { p, cut: true }));
        tests.push(Box::new(start_test::StartTest { p, cut: false }));
    }
    if let Err(err) = serve_tests(tests) {
        eprintln!("byo-boat host: {err}");
        std::process::exit(1);
    }
}

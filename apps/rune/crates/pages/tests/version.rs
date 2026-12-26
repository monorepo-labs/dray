//! The engine's number, which a reader's app tells one from the next by.

/// A changed engine under the last one's number would reach nobody who has that one.
#[cfg(unix)]
#[test]
fn the_engine_has_a_number_of_its_own() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/engine/version.sh");
    let said = std::process::Command::new(script).output().unwrap();
    let error = String::from_utf8_lossy(&said.stderr);
    assert!(said.status.success(), "{error}");
    let version = String::from_utf8(said.stdout).unwrap();
    let version = ui_pages::browser_pane::Version::parse(&version).expect("a version the client reads");
    assert!(version.accepted(), "and takes");
}

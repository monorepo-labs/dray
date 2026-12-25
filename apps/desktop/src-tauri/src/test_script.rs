//! Programs the tests write and then run.

/// Writes `body` to `path` as a program to run. A child does the writing: a
/// file written here is also held open by whatever another test is spawning,
/// until that execs, and running it meanwhile fails with "Text file busy".
#[cfg(unix)]
pub fn script(path: &std::path::Path, body: &str) {
    let wrote = std::process::Command::new("/bin/sh")
        .args(["-c", r#"printf %s "$1" > "$0" && chmod 755 "$0""#])
        .arg(path)
        .arg(body)
        .status()
        .unwrap();
    assert!(wrote.success(), "{path:?} was not written");
}

/// Windows has no mode bit to set, nor a fork to hold the file open.
#[cfg(not(unix))]
pub fn script(path: &std::path::Path, body: &str) {
    std::fs::write(path, body).unwrap();
}

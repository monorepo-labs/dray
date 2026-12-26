//! As `last.rs`, with no engine to run: the last one is told to end, and nothing can join it after.
#![cfg(unix)]

use std::io::Read;
use std::os::unix::net::UnixListener;

use ui_pages::Pages;
use ui_pages::browser_pane::installer;

#[test]
fn the_last_engine_is_told_to_end() {
    let root = std::env::temp_dir().join(format!("ui-pages-told-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    drop(Pages::new(&root));
    let socket = installer::try_socket_path().unwrap();
    let engine = UnixListener::bind(&socket).unwrap();
    drop(Pages::new(&root));
    // First, as `accept` would wait for good on a run that told nobody.
    assert!(!socket.exists());

    let mut said = String::new();
    engine.accept().unwrap().0.read_to_string(&mut said).unwrap();
    assert_eq!(said, "{\"type\":\"shutdown\"}\n");
    let _ = std::fs::remove_dir_all(root);
}

//! What `dray` says of an issue or a comment whose answer never came.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Runs `dray` with `args` against a server that reads the request, answers
/// `answer` and hangs up. Its stderr.
fn dray(args: &[&str], answer: &'static str) -> String {
    static RUN: AtomicUsize = AtomicUsize::new(0);
    let home = std::env::temp_dir().join(format!("dray-unanswered-{}-{}", std::process::id(), RUN.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&home).unwrap();
    let socket = home.join("s.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        BufReader::new(&stream).read_line(&mut String::new()).unwrap();
        stream.write_all(answer.as_bytes()).unwrap();
    });
    let ran = Command::new(env!("CARGO_BIN_EXE_dray"))
        .args(args)
        .env("DRAY_ENDPOINT", &socket)
        .env("DRAY_HOME", &home)
        .env("DRAY_NO_ANALYTICS", "1")
        .output()
        .unwrap();
    server.join().unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    assert!(!ran.status.success());
    String::from_utf8(ran.stderr).unwrap()
}

#[test]
fn an_issue_or_comment_with_no_answer_may_have_gone_through() {
    for cut in ["", "{\"status\":\"tra"] {
        let made = dray(&["issue", "new", "Broken login"], cut);
        assert!(made.contains("No answer came back, so this may have been created. Look in the tracker before you try again."), "{made}");
        let posted = dray(&["issue", "comment", "DRA-1", "Same here"], cut);
        assert!(posted.contains("this may have been posted."), "{posted}");
    }
}

#[test]
fn a_read_with_no_answer_and_a_refusal_keep_their_own_words() {
    let read = dray(&["issue", "view", "DRA-1"], "");
    assert!(read.contains("closed the connection without answering"), "{read}");
    let refused = dray(&["issue", "new", "x"], "{\"status\":\"error\",\"message\":\"Name the team.\"}\n");
    assert!(refused.contains("Name the team.") && !refused.contains("may have been"), "{refused}");
}

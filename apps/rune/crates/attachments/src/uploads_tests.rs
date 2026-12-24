//! `uploads.test.ts` and `useAttachments.test.ts`, case for case.

use std::sync::{Arc, Mutex};

use super::*;
use crate::{add, clear, files, keep_uploading, stop_uploading, take_off};

type Calls = Arc<Mutex<Vec<Value>>>;

/// An app whose uploads are answered in turn by `replies`, then by the last of
/// them, and what each was asked.
fn answering(replies: Vec<Reply>) -> (App, Calls) {
    let mut app = App::bare();
    let calls = Calls::default();
    let seen = calls.clone();
    let answer = move |args: &Value| {
        let mut seen = seen.lock().unwrap();
        seen.push(args.clone());
        replies[(seen.len() - 1).min(replies.len() - 1)].clone()
    };
    app.answer_with(&["upload_attachment"], move |_, args| answer(args));
    (app, calls)
}

fn ok(path: &str) -> Reply {
    Ok(json!(path))
}

type Heard = Rc<RefCell<Vec<Landed>>>;

fn hears(heard: &Heard) -> impl FnOnce(&mut App, Landed, &mut Tx) + 'static {
    let heard = heard.clone();
    move |_, landed, _| heard.borrow_mut().push(landed)
}

/// What an upload that answers at once answers.
fn sent(app: &mut App, server: &str, path: &str, size: u64) -> Landed {
    let heard = Heard::default();
    upload(app, server, path, size, &mut Tx::default(), hears(&heard));
    heard.take().remove(0)
}

fn pin(app: &mut App, key: Option<&str>, path: &str, size: u64) {
    crate::restore(app, key, vec![file(path, size)], &mut Tx::default());
}

fn file(path: &str, size: u64) -> Attachment {
    serde_json::from_value(json!({
        "path": path, "name": path, "mimeType": null, "size": size, "isImage": false, "preview": null,
    }))
    .unwrap()
}

fn drop_uploads(app: &mut App, path: &str) {
    forget(app, &[path.into()], &mut Tx::default());
}

#[test]
fn sends_a_file_once_and_again_only_after_it_failed() {
    let (mut app, calls) = answering(vec![Err("connection reset".into()), ok("/srv/a.png")]);
    assert_eq!(sent(&mut app, "vps", "/a.png", 10), Err("connection reset".into()));
    assert_eq!(sent(&mut app, "vps", "/a.png", 10), Ok("/srv/a.png".into()));
    assert_eq!(sent(&mut app, "vps", "/a.png", 10), Ok("/srv/a.png".into()));
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[test]
fn passes_a_servers_own_copy_through_and_never_confuses_it_with_a_file_here() {
    let (mut app, calls) = answering(vec![ok("/srv/ctx.txt")]);
    let theirs = "dray://vps/tmp/ctx.txt";
    assert_eq!(sent(&mut app, "vps", theirs, 10), Ok("/tmp/ctx.txt".into()));
    assert!(sent(&mut app, "box", theirs, 10).is_err());
    // The same path on this machine is still read and sent.
    assert_eq!(sent(&mut app, "vps", "/tmp/ctx.txt", 10), Ok("/srv/ctx.txt".into()));
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert_eq!(
        upload_of(&app, "vps", theirs).unwrap().path.as_deref(),
        Some("/tmp/ctx.txt")
    );
    assert_eq!(upload_of(&app, "box", theirs), None);
}

#[test]
fn sends_a_file_again_once_a_send_has_used_it() {
    let (mut app, _) = answering(vec![ok("/srv/1/b.txt"), ok("/srv/2/b.txt")]);
    assert_eq!(sent(&mut app, "vps", "/b.txt", 10), Ok("/srv/1/b.txt".into()));
    drop_uploads(&mut app, "/b.txt");
    assert_eq!(sent(&mut app, "vps", "/b.txt", 10), Ok("/srv/2/b.txt".into()));
}

#[test]
fn a_forgotten_transfers_late_failure_says_nothing_about_its_replacement() {
    let (mut app, calls) = answering(vec![ok("/srv/c.log")]);
    let mut tx = Tx::default();
    let first = Heard::default();
    let transfer = begin(app.part_mut(), "vps", "/c.log", 10, Box::new(hears(&first)));
    drop_uploads(&mut app, "/c.log");
    assert_eq!(sent(&mut app, "vps", "/c.log", 10), Ok("/srv/c.log".into()));

    settle(&mut app, transfer, "vps", "/c.log", 10, Err("reset".into()), &mut tx);
    assert_eq!(*first.borrow(), [Err("reset".into())]);
    // Still the replacement's upload, not restarted on the old error.
    assert_eq!(sent(&mut app, "vps", "/c.log", 10), Ok("/srv/c.log".into()));
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[test]
fn everyone_waiting_on_one_transfer_hears_where_it_landed() {
    let (mut app, calls) = answering(vec![ok("unused")]);
    let mut tx = Tx::default();
    let heard = Heard::default();
    let transfer = begin(app.part_mut(), "vps", "/w.txt", 10, Box::new(hears(&heard)));
    upload(&mut app, "vps", "/w.txt", 10, &mut tx, hears(&heard));
    assert!(heard.borrow().is_empty());
    settle(
        &mut app,
        transfer,
        "vps",
        "/w.txt",
        10,
        Ok("/srv/w.txt".into()),
        &mut tx,
    );
    assert_eq!(heard.borrow().len(), 2);
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn starts_a_pinned_file_again_when_forgotten_and_a_removed_one_never() {
    let (mut app, calls) = answering(vec![ok("/srv/d.png")]);
    let mut tx = Tx::default();
    keep_uploading(&mut app, Some("s"), "vps", false, &mut tx);
    pin(&mut app, Some("s"), "/d.png", 10);
    assert_eq!(calls.lock().unwrap().len(), 1);
    drop_uploads(&mut app, "/d.png");
    assert_eq!(calls.lock().unwrap().len(), 2);

    take_off(&mut app, Some("s"), "/d.png", &mut tx);
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[test]
fn sends_nothing_to_a_server_passed_before_the_wait_is_out() {
    let (mut app, calls) = answering(vec![ok("/srv/e.png")]);
    let mut tx = Tx::default();
    pin(&mut app, None, "/e.png", 10);
    keep_uploading(&mut app, None, "vps", true, &mut tx);
    let passed = app.part_mut::<Uploads>().turns;
    // Another tray's upload wakes every one, and must not cut the wait short.
    drop_uploads(&mut app, "/other.png");
    keep_uploading(&mut app, None, "box", true, &mut tx);
    dwelt(&mut app, passed, &mut tx);
    assert!(calls.lock().unwrap().is_empty());
    dwelt(&mut app, passed + 1, &mut tx);
    let servers: Vec<_> = calls.lock().unwrap().iter().map(|c| c["server"].clone()).collect();
    assert_eq!(servers, ["box"]);
}

#[test]
fn a_new_tasks_files_go_a_second_after_it_reached_the_machine() {
    let (mut app, calls) = answering(vec![ok("/srv/e.png")]);
    pin(&mut app, None, "/e.png", 10);
    for (stayed, sent) in [(0, 0), (900, 0), (1000, 1)] {
        let since = Instant::now() - Duration::from_millis(stayed);
        app.part_mut::<Uploads>().arrived = Some(("vps".into(), true, since));
        keep_uploading(&mut app, None, "vps", true, &mut Tx::default());
        assert_eq!(calls.lock().unwrap().len(), sent, "{stayed}ms");
    }
}

#[test]
fn a_composer_that_left_the_screen_sends_nothing_and_waits_afresh() {
    let (mut app, calls) = answering(vec![ok("/srv/e.png")]);
    let mut tx = Tx::default();
    pin(&mut app, None, "/e.png", 10);
    keep_uploading(&mut app, None, "vps", true, &mut tx);
    let turn = app.part_mut::<Uploads>().turns;
    stop_uploading(&mut app);
    dwelt(&mut app, turn, &mut tx);
    drop_uploads(&mut app, "/e.png");
    assert!(calls.lock().unwrap().is_empty());
    keep_uploading(&mut app, None, "vps", true, &mut tx);
    assert!(app.part_mut::<Uploads>().kept.as_ref().unwrap().holding);
}

#[test]
fn a_task_that_exists_and_one_settled_on_its_machine_do_not_wait() {
    let (mut app, calls) = answering(vec![ok("/srv/n")]);
    let mut tx = Tx::default();
    pin(&mut app, Some("s"), "/n", 10);
    keep_uploading(&mut app, Some("s"), "vps", false, &mut tx);
    assert_eq!(calls.lock().unwrap().len(), 1);

    let long_ago = Instant::now() - 2 * DWELL;
    app.part_mut::<Uploads>().arrived = Some(("box".into(), true, long_ago));
    pin(&mut app, None, "/m", 10);
    keep_uploading(&mut app, None, "box", true, &mut tx);
    assert_eq!(calls.lock().unwrap().len(), 2);

    keep_uploading(&mut app, None, LOCAL, true, &mut tx);
    pin(&mut app, None, "/here", 10);
    assert_eq!(calls.lock().unwrap().len(), 2, "This Mac reads the file itself");
}

#[test]
fn refuses_a_file_over_the_cap_during_the_wait_so_its_tile_says_so() {
    let (mut app, calls) = answering(vec![ok("unused")]);
    let mut tx = Tx::default();
    pin(&mut app, None, "/huge.mov", MAX_UPLOAD_BYTES + 1);
    pin(&mut app, None, "/small.mov", 10);
    keep_uploading(&mut app, None, "vps", true, &mut tx);
    assert_eq!(
        upload_of(&app, "vps", "/huge.mov").unwrap().error.as_deref(),
        Some(TOO_BIG)
    );
    assert_eq!(upload_of(&app, "vps", "/small.mov"), None);
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn forgets_a_file_on_every_server_it_went_to() {
    let (mut app, calls) = answering(vec![ok("/srv/f.txt")]);
    for _ in 0..2 {
        for server in ["vps", "box"] {
            assert!(sent(&mut app, server, "/f.txt", 10).is_ok());
        }
        drop_uploads(&mut app, "/f.txt");
    }
    assert_eq!(calls.lock().unwrap().len(), 4);
}

#[test]
fn names_the_file_a_copy_came_from_after_a_send_forgot_the_upload() {
    let (mut app, _) = answering(vec![ok("/srv/9/g.txt")]);
    assert!(sent(&mut app, "vps", "/g.txt", 10).is_ok());
    drop_uploads(&mut app, "/g.txt");
    assert_eq!(original_of(&app, "vps", "/srv/9/g.txt"), Some("/g.txt"));
    assert_eq!(original_of(&app, "box", "/srv/9/g.txt"), None);
}

#[test]
fn refuses_a_file_over_the_cap_without_sending_it() {
    let (mut app, calls) = answering(vec![ok("unused")]);
    let refused = sent(&mut app, "vps", "/big.mov", MAX_UPLOAD_BYTES + 1);
    assert!(refused.unwrap_err().contains("100MB"));
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn a_held_send_counts_the_bytes_of_all_its_files() {
    let (mut app, _) = answering(vec![ok("unused")]);
    let transfer = begin(app.part_mut(), "vps", "/a", 100, Box::new(|_, _, _| {}));
    begin(app.part_mut(), "vps", "/b", 300, Box::new(|_, _, _| {}));
    wait_for(&mut app, "prompt", "vps", &["/a".into(), "/b".into()]);
    assert_eq!(send_progress(&app, "prompt"), Some(0.0));
    let id = wire_id("vps", "/a", transfer);
    progress_event(&mut app, &json!({ "id": id, "sent": 100, "total": 100 }));
    progress_event(&mut app, &json!({ "id": "dictation", "sent": 9, "total": 9 }));
    assert_eq!(send_progress(&app, "prompt"), Some(0.25));
    stop_waiting(&mut app, "prompt");
    assert_eq!(send_progress(&app, "prompt"), None);
}

#[test]
fn a_send_hears_where_every_file_landed_in_order_or_the_first_failure() {
    let (mut app, _) = answering(vec![ok("/srv/a"), ok("/srv/b"), Err("reset".into())]);
    let mut tx = Tx::default();
    let heard = Rc::new(RefCell::new(Vec::new()));
    for files in [
        vec![file("/a", 1), file("/b", 1)],
        vec![file("/c", 1), file("/d", 1)],
        vec![],
    ] {
        let heard = heard.clone();
        upload_all(&mut app, "vps", &files, &mut tx, move |_, landed, _| {
            heard.borrow_mut().push(landed)
        });
    }
    let both = vec!["/srv/a".to_string(), "/srv/b".to_string()];
    assert_eq!(*heard.borrow(), [Ok(both), Err("reset".to_string()), Ok(vec![])]);
}

/// The reader's disk, by path, and what each upload carried, by where it landed.
#[derive(Default)]
struct Disk {
    files: HashMap<String, (String, u64)>,
    landed: HashMap<String, String>,
}

fn with_disk() -> (App, Arc<Mutex<Disk>>) {
    let mut app = App::bare();
    let disk = Arc::new(Mutex::new(Disk::default()));
    let (reads, sends) = (disk.clone(), disk.clone());
    let read = move |args: &Value| {
        let disk = reads.lock().unwrap();
        let paths = args["paths"].as_array().unwrap().iter().filter_map(Value::as_str);
        let found = paths.filter_map(|p| Some(file(p, disk.files.get(p)?.1)));
        Ok(json!(found.collect::<Vec<_>>()))
    };
    let send = move |args: &Value| {
        let mut disk = sends.lock().unwrap();
        let path = args["path"].as_str().unwrap();
        let copy = format!("/srv/{}{path}", disk.landed.len());
        let carried = disk.files[path].0.clone();
        disk.landed.insert(copy.clone(), carried);
        Ok(json!(copy))
    };
    app.answer_with(&["read_attachments", "upload_attachment"], move |cmd, args| match cmd {
        "read_attachments" => read(args),
        _ => send(args),
    });
    (app, disk)
}

const NOTES: &str = "/notes.txt";

fn put(disk: &Mutex<Disk>, text: &str, size: u64) {
    disk.lock().unwrap().files.insert(NOTES.into(), (text.into(), size));
}

fn attach(app: &mut App, tray: Option<&str>) -> bool {
    let heard = Arc::new(Mutex::new(None));
    let told = heard.clone();
    add(app, tray, vec![NOTES.into()], &mut Tx::default(), move |_, any, _| {
        *told.lock().unwrap() = Some(any);
    });
    let any = *heard.lock().unwrap();
    any.unwrap()
}

/// What the agent on `vps` reads for a send made from `tray` now.
fn read(app: &mut App, disk: &Mutex<Disk>, tray: Option<&str>) -> String {
    let file = files(app, tray).remove(0);
    let copy = sent(app, "vps", &file.path, file.size).unwrap();
    disk.lock().unwrap().landed[&copy].clone()
}

#[test]
fn sends_the_new_contents_after_a_draft_or_session_holding_it_is_gone() {
    let (mut app, disk) = with_disk();
    put(&disk, "one", 5);
    attach(&mut app, Some("draft:1"));
    assert_eq!(read(&mut app, &disk, Some("draft:1")), "one");
    clear(&mut app, Some("draft:1"), &mut Tx::default());
    put(&disk, "two", 5);
    attach(&mut app, None);
    assert_eq!(read(&mut app, &disk, None), "two");
}

#[test]
fn sends_the_new_contents_while_another_tray_still_holds_the_file() {
    let (mut app, disk) = with_disk();
    put(&disk, "one", 5);
    attach(&mut app, Some("a"));
    assert_eq!(read(&mut app, &disk, Some("a")), "one");
    put(&disk, "two", 5);
    attach(&mut app, Some("b"));
    assert_eq!(read(&mut app, &disk, Some("b")), "two");
}

#[test]
fn sends_the_new_contents_once_of_a_file_still_pinned_to_the_same_tray() {
    let (mut app, disk) = with_disk();
    put(&disk, "one", 5);
    attach(&mut app, Some("a"));
    keep_uploading(&mut app, Some("a"), "vps", false, &mut Tx::default());
    assert_eq!(read(&mut app, &disk, Some("a")), "one");
    put(&disk, "three", 9);
    assert!(attach(&mut app, Some("a")));
    assert_eq!(read(&mut app, &disk, Some("a")), "three");
    let sizes: Vec<_> = files(&app, Some("a")).iter().map(|f| f.size).collect();
    assert_eq!(sizes, [9]);
    assert_eq!(disk.lock().unwrap().landed.len(), 2);
}

#[test]
fn a_file_pinned_to_the_composer_on_screen_is_sent_once() {
    let (mut app, disk) = with_disk();
    put(&disk, "one", 5);
    keep_uploading(&mut app, Some("a"), "vps", false, &mut Tx::default());
    attach(&mut app, Some("a"));
    assert_eq!(disk.lock().unwrap().landed.len(), 1);
}

#[test]
fn still_counts_a_pinned_file_that_can_no_longer_be_read() {
    let (mut app, disk) = with_disk();
    put(&disk, "one", 5);
    attach(&mut app, Some("a"));
    disk.lock().unwrap().files.clear();
    assert!(attach(&mut app, Some("a")));
    assert!(!attach(&mut app, Some("b")));
}

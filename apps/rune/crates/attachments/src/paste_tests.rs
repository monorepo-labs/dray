//! The clipboard tests of `src-tauri/src/attachments.rs`, and what
//! `RichInput.tsx` promises of the order pastes land in.

use std::sync::{Arc, Mutex};

use rune::ClipboardImage;
use ui_base::{Value, json};

use super::*;
use crate::files;

fn offers(list: &str) -> ClipboardContent {
    ClipboardContent::default().with_offered_types(list.split(' ').map(String::from).collect())
}

#[cfg(target_os = "linux")]
#[test]
fn a_linux_paste_takes_files_then_text_then_an_image() {
    let nautilus = "x-special/gnome-copied-files text/uri-list UTF8_STRING";
    assert_eq!(want(&offers(nautilus)), Some(Want::List("text/uri-list")));
    let named = offers(nautilus).with_files([PathBuf::from("/a.png")]);
    assert_eq!(want(&named), Some(Want::Files(vec!["/a.png".into()])));
    let fork = "x-special/gnome-copied-files UTF8_STRING";
    assert_eq!(want(&offers(fork)), Some(Want::List("x-special/gnome-copied-files")));

    let text = ClipboardContent::new("words").with_offered_types(vec!["image/png".into()]);
    assert_eq!(want(&text), None);
    assert_eq!(want(&offers("text/plain;charset=utf-8 image/png")), None);
    assert_eq!(want(&offers("UTF8_STRING image/png")), None);
    let png = to_png(&bmp()).unwrap();
    let pixels = offers("text/html image/png image/bmp").with_image(ClipboardImage::from_png(png.clone()).unwrap());
    assert_eq!(want(&pixels), Some(Want::Png(png)));
    // One Rune left out, for its size.
    let huge = offers("text/html image/bmp image/png");
    assert_eq!(want(&huge), Some(Want::Image("image/png".into())));
    assert_eq!(
        want(&offers("image/x-art image/bmp")),
        Some(Want::Image("image/bmp".into()))
    );
    assert_eq!(
        want(&offers("image/x-art TARGETS")),
        Some(Want::Image("image/x-art".into()))
    );
    assert_eq!(want(&offers("TARGETS TIMESTAMP")), None);
}

#[test]
fn reads_local_paths_out_of_a_copied_file_list() {
    let list = "copy\nfile:///tmp/a%20b.txt\r\nhttps://example.com/x\n\
        file://other-box/etc/hosts\nfile://localhost/home/me/c.png\nfile://mine/d.png";
    assert_eq!(paths(list, "mine"), ["/tmp/a b.txt", "/home/me/c.png", "/d.png"]);
}

/// One red pixel.
fn bmp() -> Vec<u8> {
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&58u32.to_le_bytes());
    bmp.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
    bmp.extend_from_slice(&1i32.to_le_bytes());
    bmp.extend_from_slice(&1i32.to_le_bytes());
    bmp.extend_from_slice(&[1, 0, 24, 0]);
    bmp.extend_from_slice(&[0; 24]);
    bmp.extend_from_slice(&[0, 0, 255, 0]);
    bmp
}

#[test]
fn converts_a_pasted_image_to_png() {
    assert!(to_png(&bmp()).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(to_png(b"not an image"), None);
}

#[test]
fn sweeps_pasted_images_a_week_old() {
    let root = std::env::temp_dir().join(format!("dray-paste-test-{}", ui_base::new_id()));
    let old = save(&root, b"old").unwrap();
    let recent = save(&root, b"recent").unwrap();
    let age = |path: &str, days: u64| {
        let dir = std::fs::File::open(Path::new(path).parent().unwrap()).unwrap();
        let then = std::time::SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        dir.set_modified(then).unwrap();
    };
    age(&old, 8);
    age(&recent, 6);
    let new = save(&root, b"new").unwrap();
    let there = [&old, &recent, &new].map(|p| Path::new(p).exists());
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(there, [false, true, true]);
}

type Said = Arc<Mutex<Vec<String>>>;

fn says(said: &Said) -> impl FnOnce(&mut App, String, &mut Tx) + Send + 'static {
    let said = said.clone();
    move |_, words, _| said.lock().unwrap().push(words)
}

/// A machine whose one file is `/a.txt`; anything else is a folder.
fn machine() -> App {
    let mut app = App::bare();
    let read = |args: &Value| {
        let paths = args["paths"].as_array().unwrap().iter();
        let found = paths
            .filter(|p| *p == "/a.txt")
            .map(|p| json!({ "path": p, "name": p, "mimeType": null, "size": 1, "isImage": false, "preview": null }));
        Ok(json!(found.collect::<Vec<_>>()))
    };
    app.answer_with(&["read_attachments"], move |_, args| read(args));
    app
}

fn copied(path: &str, words: &str) -> ClipboardContent {
    ClipboardContent::new(words).with_files([PathBuf::from(path)])
}

#[test]
fn a_file_is_pinned_and_a_folder_alone_pastes_as_its_text() {
    let (mut app, mut tx) = (machine(), Tx::default());
    let said = Said::default();
    assert!(paste(&mut app, None, &copied("/a.txt", "a.txt"), &mut tx, says(&said)));
    assert!(paste(&mut app, None, &copied("/dir", "dir"), &mut tx, says(&said)));
    assert!(!paste(
        &mut app,
        None,
        &ClipboardContent::new("words"),
        &mut tx,
        says(&said)
    ));
    assert_eq!(*said.lock().unwrap(), ["dir"]);
    assert_eq!(files(&app, None).len(), 1);
}

#[test]
fn text_waits_for_the_paste_before_it() {
    let (mut app, mut tx) = (machine(), Tx::default());
    let said = Said::default();
    app.part_mut::<Pastes>().landing = true;
    assert!(paste(&mut app, None, &copied("/dir", "dir"), &mut tx, says(&said)));
    assert!(paste(
        &mut app,
        None,
        &ClipboardContent::new("words"),
        &mut tx,
        says(&said)
    ));
    assert!(said.lock().unwrap().is_empty());
    next(&mut app, &mut tx);
    assert_eq!(*said.lock().unwrap(), ["dir", "words"]);
    assert!(!paste(
        &mut app,
        None,
        &ClipboardContent::new("more"),
        &mut tx,
        says(&said)
    ));
}

#[test]
fn an_image_that_breaks_its_decoder_leaves_the_next_paste_working() {
    let (mut app, mut tx) = (machine(), Tx::default());
    let said = Said::default();
    app.part_mut::<Pastes>().landing = true;
    assert!(paste(
        &mut app,
        None,
        &ClipboardContent::new("words"),
        &mut tx,
        says(&said)
    ));
    let broken = || -> Vec<String> { panic!("a bad image") };
    off_thread(&mut app, &mut tx, broken, |app, paths, tx| {
        assert!(paths.is_empty());
        next(app, tx);
    });
    assert_eq!(*said.lock().unwrap(), ["words"]);
    assert!(!app.part_mut::<Pastes>().landing);
}

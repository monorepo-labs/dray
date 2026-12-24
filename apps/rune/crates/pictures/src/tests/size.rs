//! `lib/pictureSize.test.ts`, case for case. Its `dataUrlSize` cases are in
//! `tests/load.rs`, where a data URL is opened; `placeholderSrc` has no
//! counterpart, a placeholder being a box here and not an SVG.

use super::*;

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([8, 6, 0, 0, 0]);
    b
}

fn size(w: u32, h: u32) -> Option<Size> {
    Some(Size { w, h })
}

#[test]
fn reads_a_pngs_ihdr() {
    assert_eq!(header_size(&png(2880, 1800)), size(2880, 1800));
}

#[test]
fn reads_a_gif() {
    assert_eq!(header_size(b"GIF89a\x40\x01\xf0\x00"), size(320, 240));
}

#[test]
fn reads_a_jpegs_frame_header_past_the_segments_before_it() {
    let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10];
    b.extend([0; 14]);
    b.extend([
        0xff, 0xc2, 0x00, 0x11, 0x08, 0x07, 0x08, 0x0b, 0x40, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    assert_eq!(header_size(&b), size(2880, 1800));
}

#[test]
fn reads_a_lossless_webp() {
    // 1920×1080: 14 bits of width-1, then 14 of height-1.
    let bits: u32 = 1919 | (1079 << 14);
    let mut b = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
    b.extend(bits.to_le_bytes());
    b.extend([0; 5]);
    assert_eq!(header_size(&b), size(1920, 1080));
}

#[test]
fn answers_none_for_bytes_that_are_no_picture_or_cut_short() {
    assert_eq!(header_size(b"hello, this is plainly text"), None);
    assert_eq!(header_size(&png(2880, 1800)[..20]), None);
}

#[test]
fn sizes_outlive_a_launch_so_a_picture_is_unknown_once_per_install() {
    let mut sizes = Sizes::default();
    sizes.note("/tmp/a.png", 2880, 1800);
    assert_eq!(Sizes::load(Some(&sizes.save())).known("/tmp/a.png"), size(2880, 1800));
}

#[test]
fn tells_what_changed_and_ignores_sizes_no_picture_has() {
    let mut sizes = Sizes::default();
    assert!(sizes.note("/a.png", 10, 20));
    assert!(!sizes.note("/a.png", 10, 20));
    assert!(!sizes.note("/b.png", 0, 20));
    assert_eq!(sizes.known("/b.png"), None);
}

#[test]
fn ignores_a_stored_list_it_cannot_read() {
    let sizes = Sizes::load(Some(&json!([["/ok.png", 4, 3], "junk", ["/bad.png", -1, 3]])));
    assert_eq!(sizes.known("/ok.png"), size(4, 3));
    assert_eq!(sizes.known("/bad.png"), None);
    assert_eq!(Sizes::load(Some(&json!("junk"))).known("/ok.png"), None);
}

#[test]
fn keeps_the_newest_past_its_cap() {
    let mut sizes = Sizes::default();
    sizes.note("/first.png", 1, 1);
    sizes.note("/second.png", 1, 1);
    for i in 0..SIZES_CAP - 2 {
        sizes.note(&format!("/{i}.png"), 1, 1);
    }
    // Seen again, so it is no longer the oldest.
    sizes.note("/first.png", 1, 1);
    sizes.note("/one-more.png", 1, 1);
    assert!(sizes.known("/first.png").is_some());
    assert!(sizes.known("/second.png").is_none());
    assert_eq!(sizes.save().as_array().map(Vec::len), Some(SIZES_CAP));
}

#[test]
fn learns_the_nearest_unknown_picture_first() {
    let mut sizes = Sizes::default();
    sizes.learn("/far.png", 5000.0);
    sizes.learn("/close.png", 10.0);
    sizes.learn("/mid.png", 900.0);
    let order: Vec<_> = std::iter::from_fn(|| sizes.next()).collect();
    assert_eq!(order, ["/close.png", "/mid.png", "/far.png"]);
}

#[test]
fn skips_a_known_size_a_cancelled_one_and_asks_a_broken_file_once() {
    let mut sizes = Sizes::default();
    sizes.note("/known.png", 1, 1);
    sizes.learn("/known.png", 0.0);
    sizes.learn("/gone.png", 0.0);
    sizes.cancel("/gone.png");
    sizes.learn("/broken.png", 0.0);
    assert_eq!(sizes.next().as_deref(), Some("/broken.png"));
    sizes.no_answer("/broken.png");
    sizes.learn("/broken.png", 0.0);
    assert_eq!(sizes.next(), None);
}

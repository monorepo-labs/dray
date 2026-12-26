//! macOS keeps nothing of a still once it is dropped.
#![cfg(target_os = "macos")]

use rune_media_av::Thumbnails;

#[repr(C)]
#[derive(Default)]
struct Zone {
    blocks: u32,
    in_use: usize,
    most: usize,
    allocated: usize,
}

unsafe extern "C" {
    fn malloc_default_purgeable_zone() -> *mut std::ffi::c_void;
    fn malloc_zone_statistics(zone: *mut std::ffi::c_void, stats: *mut Zone);
}

/// What CoreGraphics holds in the zone it keeps drawn images in.
fn kept() -> u32 {
    let mut zone = Zone::default();
    // SAFETY: the system's own zone, and a struct laid out as its `malloc_statistics_t`.
    unsafe { malloc_zone_statistics(malloc_default_purgeable_zone(), &mut zone) };
    zone.blocks
}

#[test]
fn a_dropped_still_leaves_nothing_in_the_systems_image_cache() {
    let clip = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parts/files/fixtures/demo.mp4");
    let before = kept();
    for _ in 0..3 {
        let stills = Thumbnails::request(clip).at(0.0).max_size(1920).start();
        stills.wait();
        assert!(stills.frame(0).is_some_and(|still| still.is_ready()));
    }
    assert_eq!(kept(), before);
}

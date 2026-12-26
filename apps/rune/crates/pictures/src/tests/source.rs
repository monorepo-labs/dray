use super::*;

const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAIAAAASFvFNAAAAE0lEQVR4nGP8z8DAwMDAxAADCBYAG10BBKzKsJUAAAAASUVORK5CYII=";

fn image(path: Option<&str>, url: Option<&str>) -> ImageRef {
    ImageRef {
        path: path.map(Into::into),
        url: url.map(Into::into),
        mime_type: None,
    }
}

#[test]
fn a_picture_is_its_archived_copy_then_its_address_then_nothing() {
    let archived = Picture::of(&image(Some("/a/b.png"), Some("https://x/y.png"))).unwrap();
    assert_eq!(
        (archived.key.as_str(), archived.name.as_str(), archived.url),
        ("/a/b.png", "b.png", None)
    );
    let loose = Picture::of(&image(None, Some("https://x/y.png"))).unwrap();
    assert_eq!((loose.key.as_str(), loose.name.as_str()), ("https://x/y.png", "image"));
    assert_eq!(Picture::of(&image(None, None)), None);
    assert_eq!(Picture::of(&image(None, Some(""))), None);
}

#[test]
fn a_data_url_is_remembered_by_what_it_holds_not_by_all_of_it() {
    let picture = Picture::url(PNG);
    assert!(picture.key.len() < 30);
    assert_eq!(picture.key, Picture::url(PNG).key);
    assert_ne!(picture.key, Picture::url("data:image/png;base64,AAAA").key);
}

#[test]
fn reads_the_size_and_bytes_out_of_a_base64_data_url() {
    assert_eq!(data_url_size(PNG), Some(Size { w: 3, h: 2 }));
    assert!(data_url_bytes(PNG).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn a_data_url_that_is_not_base64_gives_its_bytes_and_no_size() {
    let svg = "data:image/svg+xml;utf8,<svg a='%23b'/>50%";
    assert_eq!(data_url_size(svg), None);
    assert_eq!(data_url_bytes(svg), Some(b"<svg a='#b'/>50%".to_vec()));
    assert_eq!(data_url_bytes("data:image/png;base64,***"), None);
    assert_eq!(data_url_bytes("data:image/png"), None);
    assert_eq!(data_url_size("https://x/y.png"), None);
}

#[test]
fn what_a_viewer_is_given_comes_back_as_the_same_picture() {
    for media in [
        Media::Picture(Picture::file("/tmp/a.png")),
        Media::Picture(Picture::url(PNG)),
        Media::Picture(Picture::url("https://x/y.png")),
        Media::Video("/tmp/a.mp4".into()),
    ] {
        assert_eq!(Media::from(&media.shown()), media);
    }
}

/// A JPEG's frame header can sit past its metadata.
#[test]
fn looks_past_the_first_64kb_for_a_size() {
    let mut jpeg = vec![0xff, 0xd8];
    for _ in 0..2 {
        jpeg.extend([0xff, 0xe1, 0xff, 0xff]);
        jpeg.extend(std::iter::repeat_n(0, 0xffff - 2));
    }
    jpeg.extend([0xff, 0xc0, 0, 17, 8, 2, 128, 4, 0, 3, 0, 0, 0, 0, 0, 0]);
    let url = format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&jpeg)
    );
    assert_eq!(data_url_size(&url), Some(Size { w: 1024, h: 640 }));
}

#[test]
fn reads_only_files_inside_drays_own_folders_links_followed() {
    let dir = std::env::temp_dir().join(format!("ui-pictures-{}", std::process::id()));
    let (own, out) = (dir.join("own"), dir.join("out.png"));
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("a.png"), "a").unwrap();
    std::fs::write(&out, "b").unwrap();
    let folders = [own.clone()];
    let ok = |path: &Path| within(path.to_str().unwrap(), &folders).is_some();
    assert!(ok(&own.join("a.png")));
    assert!(!ok(&out));
    assert!(!ok(&own.join("../out.png")));
    assert!(!ok(&own.join("missing.png")));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&out, own.join("link.png")).unwrap();
        assert!(!ok(&own.join("link.png")));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn remembers_sizes_of_paths_alone_across_launches() {
    let rows = ui_base::json!([["/a.png", 1, 2], ["data:ff", 3, 4], ["https://x/y.png", 5, 6]]);
    assert_eq!(paths_only(rows), ui_base::json!([["/a.png", 1, 2]]));
}

#[test]
fn an_animation_is_known_by_what_its_header_says() {
    let chunk = |kind: &[u8], long: u32| [&long.to_be_bytes()[..], kind, &vec![0; long as usize + 4]].concat();
    let png = |kinds: &[(&[u8], u32)]| {
        let chunks = kinds.iter().flat_map(|(kind, long)| chunk(kind, *long));
        b"\x89PNG\r\n\x1a\n".iter().copied().chain(chunks).collect::<Vec<_>>()
    };
    assert!(moves(&png(&[
        (b"IHDR", 13),
        (b"iCCP", 300),
        (b"acTL", 8),
        (b"IDAT", 5)
    ])));
    assert!(!moves(&png(&[(b"IHDR", 13), (b"IDAT", 5), (b"acTL", 8)])));
    assert!(!moves(&png(&[(b"IHDR", 13)])[..30]), "cut short");
    let webp = |flags: u8| [b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".as_slice(), &[flags, 0, 0, 0]].concat();
    assert!(moves(&webp(0x22)));
    assert!(!moves(&webp(0x20)));
    assert!(moves(b"GIF89a"));
}

#[test]
fn a_picture_comes_with_a_small_copy_of_itself() {
    let decoder = ImageCache::new(Arc::new(|| {}));
    let seen = Seen {
        density: 2.0,
        window: (1200.0, 800.0),
    };
    let small_in = |name: &str, room| {
        let bytes = std::fs::read(format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        decode(&decoder, bytes.into(), &[room], seen).unwrap().small
    };
    let small = |name| small_in(name, Room::Within(600.0, 288.0));
    assert_eq!(small("wide.png").unwrap().size(), (200, 125));
    assert_eq!(small("small.png").unwrap().size(), (120, 60), "no larger than it is");
    assert!(small("moves.gif").is_none(), "an animation keeps its pixels");
    assert!(
        small_in("wide.png", Room::Whole).is_none(),
        "it has smaller ones already"
    );
}

#[test]
fn a_see_through_edge_keeps_its_colour_in_the_small_copy() {
    let edge = [[200, 100, 40, 255], [0, 0, 0, 0]].concat();
    assert_eq!(averaged(edge, (2, 1), (1, 1)), [199, 100, 40, 128]);
}

use super::*;

fn element(id: &[u8], body: &[u8]) -> Vec<u8> {
    let size = 0x4000 | body.len() as u16;
    [id, &size.to_be_bytes(), body].concat()
}

fn track(kind: u8) -> Vec<u8> {
    let number = element(&[0xD7], &[1]);
    element(&[0xAE], &[number, element(&[0x83], &[kind])].concat())
}

/// A file of tracks of these kinds, behind the elements a muxer writes first.
fn matroska(kinds: &[u8]) -> Vec<u8> {
    let tracks: Vec<u8> = kinds.iter().flat_map(|kind| track(*kind)).collect();
    let segment = [
        element(&[0x11, 0x4D, 0x9B, 0x74], &[0; 40]),
        element(&[0xEC], &[0; 200]),
        element(&[0x16, 0x54, 0xAE, 0x6B], &tracks),
        element(&[0x1F, 0x43, 0xB6, 0x75], &[0; 9]),
    ];
    // As a live recorder leaves its size: not known.
    let open = [&[0x18, 0x53, 0x80, 0x67, 0x01][..], &[0xFF; 7]].concat();
    [element(&[0x1A, 0x45, 0xDF, 0xA3], &[0; 20]), open, segment.concat()].concat()
}

fn read(file: &[u8]) -> Option<Tracks> {
    tracks(&mut |at, into| {
        let rest = file.get(at as usize..).unwrap_or_default();
        // Fewer than asked for, as a server may.
        let count = rest.len().min(into.len()).min(5);
        into[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    })
}

#[test]
fn a_matroska_file_says_what_its_tracks_are() {
    let of = |picture, sound| Some(Tracks { picture, sound });
    assert_eq!(read(&matroska(&[2])), of(false, true));
    assert_eq!(read(&matroska(&[1, 2])), of(true, true));
    assert_eq!(read(&matroska(&[2, 1])), of(true, true));
    assert_eq!(read(&matroska(&[1])), of(true, false));
    assert_eq!(read(&matroska(&[17])), of(false, false));
}

#[test]
fn a_file_cut_short_or_of_another_kind_says_nothing() {
    let whole = matroska(&[1, 2]);
    for end in 0..whole.len() {
        read(&whole[..end]);
    }
    assert_eq!(read(&whole[..80]), None);
    assert_eq!(read(b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2"), None);
    assert_eq!(read(&[0; 64]), None);
    assert_eq!(read(&[0xFF; 64]), None);
}

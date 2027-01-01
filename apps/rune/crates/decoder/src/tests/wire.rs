use super::*;

fn head(kind: u32, serial: u32, a: i64, b: i64, more: &[u8]) -> Vec<u8> {
    let mut all = Vec::new();
    say(&mut all, kind, serial, a, b, more).unwrap();
    all
}

fn shape(words: [u32; 8]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn refused(said: &[u8]) -> bool {
    hear(&mut &*said).is_err_and(|e| e.kind() == io::ErrorKind::InvalidData)
}

#[test]
fn a_picture_on_its_side_has_its_size_upright() {
    let said = head(2, 0, 6_500_000, 3, &shape([640, 360, 0, 0, 0, 0, 1, 0]));
    let What::Open(about) = hear(&mut &said[..]).unwrap().what else {
        panic!()
    };
    let expected = About {
        length: Some(6.5),
        size: Some((360, 640)),
        sound: true,
    };
    assert_eq!(about, expected);
}

#[test]
fn a_sound_with_no_length_says_neither() {
    let said = head(2, 0, -1, 2, &shape([0; 8]));
    let What::Open(about) = hear(&mut &said[..]).unwrap().what else {
        panic!()
    };
    assert_eq!((about.length, about.size, about.sound), (None, None, true));
}

#[test]
fn a_frame_comes_whole() {
    let mut body = shape([4, 2, 1, 0, 1, 0, 0, 0]);
    body.extend([10; 8]);
    body.extend([20; 4]);
    let said = hear(&mut &head(4, 3, 250_000, 0, &body)[..]).unwrap();
    let What::Frame(frame) = said.what else { panic!() };
    assert_eq!((said.serial, frame.at), (3, 0.25));
    assert_eq!(frame.bytes.format, Format::Nv12Full);
    assert_eq!(frame.bytes.planes, [vec![10; 8], vec![20; 4]]);
}

#[test]
fn what_makes_no_sense_is_refused() {
    let frame = |words, len: usize| {
        let mut body = shape(words);
        body.resize(body.len() + len, 0);
        head(4, 1, 0, 0, &body)
    };
    // Shorter and longer than its size says, odd, huge, and of no known kind.
    assert!(refused(&frame([4, 2, 0, 0, 0, 0, 0, 0], 11)));
    assert!(refused(&frame([4, 2, 0, 0, 0, 0, 0, 0], 13)));
    assert!(refused(&frame([3, 2, 0, 0, 0, 0, 0, 0], 9)));
    assert!(refused(&frame([1 << 31, 1 << 31, 0, 0, 0, 0, 0, 0], 12)));
    assert!(refused(&frame([4, 2, 9, 0, 0, 0, 0, 0], 12)));
    // A read of too much, or from before the file.
    assert!(refused(&head(1, 0, 0, 1 << 30, &[])));
    assert!(refused(&head(1, 0, -1, 10, &[])));
    assert!(refused(&head(77, 0, 0, 0, &[])));
    // A length no machine holds, which must not be asked of memory.
    let mut endless = head(7, 0, 0, 0, &[]);
    endless[24..].fill(0xff);
    assert!(refused(&endless));
}

#[test]
fn one_cut_short_is_over() {
    let said = head(7, 0, 0, 0, b"why");
    let over = hear(&mut &said[..said.len() - 1]).err().unwrap();
    assert_eq!(over.kind(), io::ErrorKind::UnexpectedEof);
}

use super::*;
use crate::motion::Pace;

/// A disc that fills its picture, as the widest bodies do.
fn body(px: u32) -> Pixels {
    let mut bytes = Vec::new();
    for y in 0..px {
        for x in 0..px {
            let [dx, dy] = [x, y].map(|v| (v as f32 + 0.5) / px as f32 - 0.5);
            let edge = (0.5 - dx.hypot(dy)) * px as f32;
            let a = (edge + 0.5).clamp(0.0, 1.0);
            bytes.extend([(x * 200 / px) as u8, 90, (y * 200 / px) as u8, (a * 255.0) as u8]);
        }
    }
    Pixels::from_rgba(px, px, bytes)
}

fn alpha(of: &Pixels) -> (usize, impl Fn(usize, usize) -> u8) {
    let (w, h, bytes) = of.to_rgba().unwrap();
    assert_eq!(w, h);
    let w = w as usize;
    (w, move |x, y| bytes[(y * w + x) * 4 + 3])
}

/// The disc's width in pixels, by its middle row's ink.
fn width(of: &Pixels) -> f32 {
    let (px, alpha) = alpha(of);
    (0..px).map(|x| f32::from(alpha(x, px / 2)) / 255.0).sum()
}

#[test]
fn at_its_own_size_it_is_the_body() {
    let body = body(40);
    let grown = Grown::new(&body).unwrap();
    grown.grow(1.04);
    grown.grow(1.0);
    let (px, room) = (grown.px, grown.room);
    let (ours, theirs) = (grown.picture().0.to_rgba().unwrap().2, body.to_rgba().unwrap().2);
    for y in 0..40 {
        for x in 0..40 {
            let ours = &ours[((y + room) * px + x + room) * 4..][..4];
            let theirs = &theirs[(y * 40 + x) * 4..][..4];
            // What is not there has no colour to keep.
            assert!(
                ours == theirs || (ours[3], theirs[3]) == (0, 0),
                "{ours:?} for {theirs:?}"
            );
        }
    }
    assert_eq!(grown.picture().1, room as f32 / 40.0);
}

#[test]
fn it_grows_about_its_middle_in_a_picture_of_one_size() {
    let deepest = Pace::new(false, Some(1.0), false).breathe;
    for px in [16, 40, 192] {
        let grown = Grown::new(&body(px)).unwrap();
        let (side, was) = (grown.px, width(grown.picture().0));
        grown.grow(deepest);
        let now = width(grown.picture().0);
        assert!((now / was - deepest).abs() < 0.01, "{was} to {now}");
        let (px, alpha) = alpha(grown.picture().0);
        assert_eq!(px, side);
        for i in 0..px {
            assert_eq!(alpha(i, px / 2), alpha(px - 1 - i, px / 2));
            assert_eq!((alpha(i, 0), alpha(0, i)), (0, 0), "cut off at the edge");
        }
    }
}

#[test]
fn a_step_too_small_to_see_draws_nothing() {
    let grown = Grown::new(&body(40)).unwrap();
    grown.grow(1.02);
    let was = grown.picture().0.signature();
    grown.grow(1.0201);
    assert_eq!(grown.picture().0.signature(), was);
    grown.grow(1.021);
    assert_ne!(grown.picture().0.signature(), was);
}

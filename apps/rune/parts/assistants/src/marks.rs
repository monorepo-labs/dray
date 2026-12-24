//! Google's mark, which only a sign-in draws.

use rune::{Color, El, Shape, canvas};

const GOOGLE: [(u32, &str); 4] = [
    (
        0xffc107,
        "M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 13 4 4 13 4 24s9 20 20 20 20-9 20-20c0-1.3-.1-2.4-.4-3.5z",
    ),
    (
        0xff3d00,
        "m6.3 14.7 6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z",
    ),
    (
        0x4caf50,
        "M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-8l-6.5 5C9.5 39.6 16.2 44 24 44z",
    ),
    (
        0x1976d2,
        "M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z",
    ),
];

/// Google's mark in its own colours, as the sign-in gate draws it.
pub fn google(size: f32) -> El {
    let mark = GOOGLE
        .iter()
        .fold(Shape::new(), |s, (ink, path)| s.fill_svg(path, Color::srgb(*ink)))
        .view_box(48.0, 48.0);
    canvas(mark).size(size, size)
}

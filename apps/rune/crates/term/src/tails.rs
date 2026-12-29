//! Where an underline breaks for a character's tail. xterm.js strokes the
//! character in the cell's own colour, three pixels wide, before setting it, and
//! the stroke reaches down over the line. This is how far, in Geist Mono at
//! 12px, measured in a browser.

/// How deep the stroke of `c` reaches, as `(x, depth)`: pixels from the cell's
/// left, and below the baseline. Only where past three, which no line is above.
pub fn of(c: char, bold: bool) -> &'static [(f32, f32)] {
    let (regular, heavy): (&[_], &[_]) = match c {
        ',' | ';' => (
            &[(0.8, 3.45), (4.6, 3.45), (4.7, 3.30)],
            &[(0.6, 3.45), (4.7, 3.45), (4.8, 3.38), (4.9, 3.10)],
        ),
        'g' => (
            &[
                (1.6, 3.05),
                (2.5, 3.35),
                (3.3, 3.45),
                (3.9, 3.45),
                (4.7, 3.35),
                (5.6, 3.05),
            ],
            &[
                (1.5, 3.05),
                (2.4, 3.35),
                (3.3, 3.45),
                (4.4, 3.40),
                (5.2, 3.23),
                (5.6, 3.07),
            ],
        ),
        'j' => (
            &[(-0.1, 3.30), (3.7, 3.30), (4.2, 3.25), (4.9, 3.05)],
            &[(-0.3, 3.30), (3.4, 3.30), (4.1, 3.23), (4.7, 3.07)],
        ),
        'p' => (&[(-0.5, 3.30), (3.4, 3.30)], &[(-0.8, 3.30), (3.7, 3.30)]),
        'q' => (&[(3.8, 3.30), (7.7, 3.30)], &[(3.4, 3.30), (8.0, 3.30)]),
        'y' => (
            &[
                (0.2, 3.30),
                (2.7, 3.30),
                (3.5, 3.15),
                (3.6, 3.20),
                (3.7, 3.43),
                (3.8, 3.13),
            ],
            &[(-0.1, 3.30), (2.6, 3.30), (3.4, 3.20), (3.9, 3.05)],
        ),
        _ => (&[], &[]),
    };
    if bold { heavy } else { regular }
}

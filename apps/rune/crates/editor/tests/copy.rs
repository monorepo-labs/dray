//! `lib/chipCopy.test.ts`, and the rule its `covers` holds.

use ui_editor::{Chip, spell_chips, text_with_chips};

#[test]
fn copies_a_chip_as_the_path_it_stands_for() {
    let chips = [
        Chip {
            face: "@Footer.js:12",
            text: "src/Footer.js:12",
        },
        Chip {
            face: "@fx",
            text: "/home/user/.local/bin/fx",
        },
    ];
    assert_eq!(
        spell_chips("Changed @Footer.js:12 and @fx today.", &chips),
        "Changed src/Footer.js:12 and /home/user/.local/bin/fx today."
    );
}

#[test]
fn spells_two_chips_of_one_face_in_order() {
    let chips = [
        Chip {
            face: "@a.ts",
            text: "/x/a.ts",
        },
        Chip {
            face: "@a.ts",
            text: "/y/a.ts",
        },
    ];
    assert_eq!(spell_chips("@a.ts then @a.ts", &chips), "/x/a.ts then /y/a.ts");
}

#[test]
fn leaves_text_with_no_chip_alone() {
    assert_eq!(spell_chips("ssh -t /a/fx", &[]), "ssh -t /a/fx");
}

#[test]
fn a_chip_cut_in_half_copies_the_half_taken() {
    let drawn = "see @a.ts now";
    let chips = [(4..9, "/x/a.ts")];
    assert_eq!(text_with_chips(drawn, 0..13, &chips), "see /x/a.ts now");
    assert_eq!(text_with_chips(drawn, 4..9, &chips), "/x/a.ts");
    assert_eq!(text_with_chips(drawn, 0..7, &chips), "see @a.");
    assert_eq!(text_with_chips(drawn, 5..13, &chips), "a.ts now");
}

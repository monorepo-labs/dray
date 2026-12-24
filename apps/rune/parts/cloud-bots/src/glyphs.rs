//! Lucide's glyphs at the stroke this page asks for, where it isn't the usual 2.

use rune::Icon;

macro_rules! stroked {
    ($(#[$doc:meta])* $name:ident, $id:literal, $width:literal, $view:literal, $path:literal) => {
        $(#[$doc])*
        pub static $name: Icon = Icon::svg(
            $id,
            concat!(
                r#"<svg viewBox=""#, $view, r#"" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width=""#,
                $width, r#""><path d=""#, $path, r#""/></svg>"#
            ),
        );
    };
}

stroked!(CHEVRON_DOWN, "cloud-chevron", "2.4", "0 0 24 24", "m6 9 6 6 6-6");
stroked!(PLUS, "cloud-plus", "2.4", "0 0 24 24", "M5 12h14M12 5v14");
stroked!(CHECK, "cloud-check", "3", "0 0 24 24", "M20 6 9 17l-5-5");
stroked!(
    /// On a picked tile, where it is smaller still.
    CHECK_BOLD,
    "cloud-check-bold",
    "3.5",
    "0 0 24 24",
    "M20 6 9 17l-5-5"
);
stroked!(SKIP, "cloud-skip", "2.2", "0 0 20 20", "m6 5 4.5 5L6 15M14 5v10");

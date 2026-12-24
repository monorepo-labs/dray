//! `./snap markdown`

use rune::col;
use ui_base::{App, fixture, snapshot};
use ui_markdown::{Markdown, Menu, Paths, Reading, TableMenu, Whose, ask_link, link_dialog, markdown_doc};
use ui_pictures::supply;

const PROSE: &str = include_str!("../fixtures/scenes/prose.md");
const FENCES: &str = include_str!("../fixtures/scenes/fences.md");
const TABLE: &str = include_str!("../fixtures/scenes/table.md");
const PATHS: &str = include_str!("../fixtures/scenes/paths.md");
const IMAGES: &str = include_str!("../fixtures/scenes/images.md");
const BLOCKED: &str = include_str!("../fixtures/scenes/blocked.md");

/// What a picture, a break or a raw tag does to the line round it.
const EDGES: &str = include_str!("../fixtures/scenes/edges.md");
/// Pictures and words wider than where they stand.
const WIDE: &str = include_str!("../fixtures/scenes/wide.md");

const HALF: &str = "A run in the middle of a list:\n\n- one **bold run still open and [a link](https://exam";
const HALF_PICTURE: &str = "Before it.\n\n![a picture](https://pics.ex";

/// In an issue or a pull request, where pictures are no gallery.
const PLAIN: &str = "Words.\n\n![gone](https://pics.example/gone.png)\n\n![four](https://pics.example/4.png)\n\nAfter.";

/// Taller than a block of code stands.
fn long_fence() -> String {
    let lines: Vec<_> = (1..=30).map(|n| format!("line {n}")).collect();
    format!("```sh\n{}\n```\n\nEnd.\n", lines.join("\n"))
}

/// A flat picture `w` by `h` points in one colour.
fn flat(w: u32, h: u32, [r, g, b]: [u8; 3]) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="rgb({r},{g},{b})"/></svg>"#
    )
}

fn pictures(app: &mut App) {
    for (name, w, h, rgb) in [
        ("p1.svg", 28, 18, [220, 80, 60]),
        ("badge.svg", 88, 20, [60, 160, 90]),
        ("1.png", 640, 360, [90, 120, 200]),
        ("2.png", 360, 640, [200, 150, 60]),
        ("3.png", 320, 200, [120, 80, 180]),
        ("4.png", 900, 300, [70, 170, 170]),
    ] {
        let url = format!("https://pics.example/{name}");
        supply(app, &url, flat(w, h, rgb).as_bytes());
    }
}

/// Stages one text as an agent's reply in the chat's column.
macro_rules! reply {
    ($app:expr, $height:expr, $source:expr, |$md:ident, $a:ident| $more:expr) => {{
        fixture::world($app);
        pictures($app);
        $app.stage((768.0, $height), |$a| {
            let $md = Markdown::new("m", $source).width(736.0).paths(Paths::Found);
            col().w_full().padding(16.0).child($more.render($a))
        });
    }};
}

fn main() {
    snapshot::run(&[
        ("prose", |app| reply!(app, 840.0, PROSE, |md, a| md.session(a, "idle"))),
        ("details", |app| {
            reply!(app, 870.0, PROSE, |md, a| md.session(a, "idle"));
            app.part_mut::<Reading>().turn("m/1");
        }),
        ("fences", |app| {
            reply!(app, 540.0, FENCES, |md, a| md.session(a, "idle"))
        }),
        ("streaming", |app| {
            reply!(app, 420.0, &FENCES[..260], |md, a| md
                .session(a, "idle")
                .streaming(true));
            let growing = app.part_mut::<Reading>().fences.entry("m".into()).or_default();
            let code = FENCES[..200]
                .split_once("```")
                .and_then(|(_, rest)| rest.split_once('\n'));
            let (lang, code) = code.expect("the scene opens with a fence");
            growing.fences.grew(lang, code, 0.0);
            growing.fences.settle(1.0);
        }),
        ("long-fence", |app| {
            reply!(app, 480.0, long_fence(), |md, a| md.session(a, "idle"))
        }),
        ("long-fence-streaming", |app| {
            reply!(app, 480.0, long_fence(), |md, a| md.session(a, "idle").streaming(true))
        }),
        ("table", |app| reply!(app, 420.0, TABLE, |md, a| md.session(a, "idle"))),
        ("table-menu", |app| {
            reply!(app, 440.0, TABLE, |md, a| md.session(a, "idle"));
            app.use_parts(&[&TableMenu]);
            app.part_mut::<Reading>().menu = Some(Menu {
                id: "m/1".into(),
                cells: Vec::new(),
                over: true,
                within: false,
            });
        }),
        ("paths", |app| reply!(app, 160.0, PATHS, |md, a| md.session(a, "idle"))),
        ("paths-no-cwd", |app| reply!(app, 160.0, PATHS, |md, _a| md)),
        ("images", |app| {
            reply!(app, 960.0, IMAGES, |md, a| md.session(a, "idle"))
        }),
        ("images-plain", |app| {
            supply(app, "https://pics.example/gone.png", b"");
            reply!(app, 420.0, PLAIN, |md, _a| md.paths(Paths::Off))
        }),
        ("edges", |app| reply!(app, 860.0, EDGES, |md, a| md.session(a, "idle"))),
        ("wide", |app| reply!(app, 1050.0, WIDE, |md, a| md.session(a, "idle"))),
        ("half-written", |app| {
            reply!(app, 120.0, HALF, |md, a| md.session(a, "idle").streaming(true))
        }),
        ("half-picture", |app| {
            reply!(app, 190.0, HALF_PICTURE, |md, a| md.session(a, "idle").streaming(true))
        }),
        ("blocked-link", |app| {
            reply!(app, 120.0, BLOCKED, |md, _a| md.paths(Paths::Off))
        }),
        ("link-dialog", |app| {
            app.stage((1200.0, 800.0), |app| {
                link_dialog(app);
                col()
            });
            ask_link(
                app,
                "https://example.com/a/long/address/whose/tail/is/where/it/lies?next=https://evil.example/login&token=0123456789abcdef",
            );
        }),
        ("doc", |app| {
            app.stage((768.0, 870.0), |app| {
                markdown_doc(app, "doc", PROSE, Paths::Written, &Whose::default())
            });
        }),
    ]);
}

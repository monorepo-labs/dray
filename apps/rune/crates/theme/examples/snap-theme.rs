//! `./snap theme`. What the theme gives, drawn from the theme alone.

use rune::{Color, El, ScrollSpec, col, el, row, text};
use ui_base::kit::shadows;
use ui_base::theme::{Mode, Palette, SCROLL_BAR, ScrollBar, Theme, motion, radius, swatches, type_};
use ui_base::{App, snapshot};

/// App.css's colours, in the order the board shows them.
const COLORS: &[&str] = &[
    "--background",
    "--foreground",
    "--card",
    "--popover",
    "--composer",
    "--picker",
    "--muted",
    "--muted-foreground",
    "--secondary",
    "--accent",
    "--primary",
    "--primary-foreground",
    "--button-primary",
    "--button-primary-foreground",
    "--ring",
    "--border",
    "--input",
    "--hairline",
    "--hairline-strong",
    "--edge-surface",
    "--surface-card",
    "--surface-raised",
    "--surface-selected",
    "--surface-well",
    "--surface-frame",
    "--surface-sheet",
    "--surface-thumb",
    "--sidebar-accent",
    "--sidebar-border",
    "--veil-card",
    "--veil-raised",
    "--veil-strong",
    "--veil-selected",
    "--veil-float",
    "--veil-panel",
    "--card-edge",
    "--destructive",
    "--accent-add",
    "--accent-merged",
    "--accent-merge",
    "--accent-merge-hover",
    "--accent-thinking",
    "--accent-command",
    "--accent-mention",
    "--accent-issue",
    "--accent-session",
    "--reaction",
    "--break-card",
    "--break-ink",
    "--break-stripe",
];

const SHADOWS: &[&str] = &[
    "--shadow-button",
    "--shadow-surface",
    "--shadow-sheet",
    "--shadow-card",
    "--shadow-ring",
    "--shadow-composer",
    "--shadow-raised-card",
];

const BOARD: (f32, f32) = (1000.0, 640.0);

/// Every colour as a chip and in its own ink, then type, corners and shadows.
fn board(look: &Theme) -> El {
    let chip = |name: &&str| {
        let color = look.var(name);
        row()
            .w(190.0)
            .h(32.0)
            .items_center()
            .gap(8.0)
            .child(
                el().size(24.0, 24.0)
                    .radius(radius::MD)
                    .fill(color)
                    .border(1.0, look.c.border),
            )
            .child(text(name[2..].to_string()).font(type_::TINY).color(look.c.foreground))
            .child(text("Aa").font(type_::UI).color(color))
    };
    let column = |names: &[&str]| col().children(names.iter().map(chip));
    let word = |name: &str, font| text(name.to_string()).font(font).color(look.c.foreground);
    let samples = [
        ("Chat 15", type_::CHAT),
        ("Code 14", type_::CODE),
        ("Tool 13", type_::TOOL),
        ("Interface 13", type_::UI),
        ("Prompt 15", type_::PROMPT),
        ("Medium 13", type_::medium(type_::UI)),
        ("Semibold 15", type_::semibold(type_::CHAT)),
    ];
    let corner = |r| el().size(40.0, 40.0).radius(r).fill(look.c.muted);
    let corners = [radius::SM, radius::MD, radius::LG, radius::XL, radius::XXL].map(corner);
    let shadow = |name: &&str| {
        col()
            .w(120.0)
            .items_center()
            .gap(12.0)
            .child(
                shadows(el(), look.shadow(name))
                    .size(80.0, 40.0)
                    .radius(radius::LG)
                    .fill(look.c.card),
            )
            .child(
                text(name[9..].to_string())
                    .font(type_::TINY)
                    .color(look.c.muted_foreground),
            )
    };
    col()
        .size(BOARD.0, BOARD.1)
        .padding(16.0)
        .gap(24.0)
        .fill(look.backdrop())
        .child(row().gap(4.0).children(COLORS.chunks(10).map(column)))
        .child(
            row()
                .items_center()
                .gap(24.0)
                .children(samples.map(|(name, font)| word(name, font))),
        )
        .child(
            row()
                .items_center()
                .gap(12.0)
                .children(corners)
                .child(bubble(look, None))
                .child(bubble(look, Some("#3fe0a0"))),
        )
        .child(row().children(SHADOWS.iter().map(shadow)))
}

/// A message as the reader sent it, plain or running a branded plugin's command.
fn bubble(look: &Theme, brand: Option<&str>) -> El {
    let on = |property: &str| match brand {
        Some(brand) => look.branded_bubble(brand, property),
        None => look.bubble(property),
    };
    let word = |name: &str, ink| text(name.to_string()).font(type_::CHAT).color(ink);
    let tag = |name, token: &str| word(name, on(token).unwrap_or(look.var(token)));
    row()
        .px(16.0)
        .py(10.0)
        .gap(6.0)
        .radius(radius::XXL)
        .fill(on("background").unwrap_or(look.c.muted))
        .child(word("Sent", on("color").unwrap_or(look.c.foreground)))
        .child(tag("/plan", "--accent-command"))
        .child(tag("@app.ts", "--accent-mention"))
        .child(tag("#12", "--accent-issue"))
}

/// A window's bones in one look: the frame, the sheet and what is raised on it.
fn window(look: &Theme, size: (f32, f32), name: &str) -> El {
    let label = |s: &str, ink| text(s.to_string()).font(type_::UI).color(ink);
    let card = |fill, name: &str| {
        el().w_full()
            .padding(10.0)
            .radius(radius::LG)
            .border(1.0, look.c.border)
            .fill(fill)
            .child(label(name, look.c.foreground))
    };
    let sheet = shadows(col(), look.shadow("--shadow-sheet"))
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .padding(12.0)
        .gap(8.0)
        .radius(radius::SHEET)
        .fill(look.sheet())
        .child(label(name, look.c.foreground))
        .child(label("Muted text", look.c.muted_foreground))
        .child(card(look.c.card, "Card"))
        .child(card(look.c.popover, "Popover"))
        .child(card(look.c.composer, "Composer"))
        .child(card(look.c.muted, "Muted"));
    let side = col()
        .w(64.0)
        .padding(8.0)
        .gap(6.0)
        .child(label("Side", look.c.foreground))
        .child(el().w_full().h(24.0).radius(radius::MD).fill(look.sidebar_selected()));
    let edge = || el().fill(look.frame_scrim());
    let body = row()
        .grow(1.0)
        .min_h(0.0)
        .child(side.h_full().fill(look.frame_scrim()))
        .child(sheet)
        .child(edge().w(8.0).h_full());
    col()
        .size(size.0, size.1)
        .fill(look.window())
        .child(edge().h(8.0).w_full())
        .child(body)
        .child(edge().h(8.0).w_full())
}

fn tokens(app: &mut App) {
    app.stage(BOARD, |app| board(app.look()));
}

fn palettes(app: &mut App) {
    app.stage((1100.0, 640.0), |_| {
        let line = |dark| {
            row().children(
                Palette::ALL.map(|p| window(&Theme::new(p, dark, false), (220.0, 320.0), p.label()).key(p.id())),
            )
        };
        col().child(line(true).key("dark")).child(line(false).key("light"))
    });
}

/// Over stripes, so what glass lets through can be seen. A Mac blurs what is there.
fn glass(app: &mut App) {
    app.stage((880.0, 640.0), |_| {
        let stripe = |i: usize| {
            let ink = [0x3b82f6, 0xf97316, 0x111111, 0xffffff][i % 4];
            el().key(i.to_string()).h_full().w(27.5).fill(Color::srgb(ink))
        };
        let of = |dark: bool| {
            row().children([Palette::Gruvbox, Palette::Catppuccin].into_iter().flat_map(move |p| {
                [false, true].map(|glass| {
                    let name = format!("{} {}", p.label(), if glass { "glass" } else { "flat" });
                    window(&Theme::new(p, dark, glass), (220.0, 320.0), &name).key(name)
                })
            }))
        };
        let behind = row().absolute(0.0, 0.0).w_full().h_full().children((0..32).map(stripe));
        el().w_full()
            .h_full()
            .child(behind)
            .child(col().child(of(true).key("dark")).child(of(false).key("light")))
    });
}

fn picker(app: &mut App) {
    app.stage((480.0, 200.0), |app| {
        let look = app.look();
        let of = |compact| {
            let key = if compact { "compact" } else { "full" };
            swatches(look, app.mode(), true, compact, App::pick_palette)
                .key(key)
                .label("Theme")
        };
        col()
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(24.0)
            .fill(look.backdrop())
            .child(of(false))
            .child(of(true))
    });
}

fn moving(app: &mut App) {
    app.stage((480.0, 200.0), |app| {
        let look = app.look();
        let line = |i: i32| text(format!("Line {i}")).font(type_::UI).color(look.c.foreground);
        let list = |key: &str, style| {
            col()
                .key(key.to_string())
                .size(140.0, 152.0)
                .pr(SCROLL_BAR)
                .scroll(ScrollSpec::default())
                .children((1..30).map(line))
                .scroll_bar_styled(style)
        };
        let shimmer = motion::shimmer(look, |ink| text("Thinking about it").font(type_::CHAT).color(ink));
        row()
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(24.0)
            .fill(look.backdrop())
            .child(list("always", look.scroll_bar()))
            .child(list("hover", look.scroll_bar_overlay()))
            .child(shimmer)
    });
}

fn main() {
    snapshot::run(&[
        ("tokens-default-dark", tokens),
        ("tokens-default-light", |app| {
            app.prefs.set(Mode::KEY, "light");
            tokens(app);
        }),
        ("tokens-all-palettes", palettes),
        ("swatches", picker),
        ("swatches-focused", |app| {
            picker(app);
            // Where focus stays when the chord moves the pick from under it.
            rune::scene_focus(Palette::Gruvbox.id(), true);
            rune::scene_hover(Palette::Cobalt2.id());
        }),
        ("flat-vs-glass", glass),
        ("zoom-150", |app| {
            app.prefs.set("ade.zoom", 1.5);
            app.stage((800.0, 533.0), |app| board(app.look()));
        }),
        ("moving", moving),
        ("moving-hovered", |app| {
            moving(app);
            rune::scene_hover("hover");
        }),
    ]);
}

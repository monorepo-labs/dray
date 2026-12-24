//! `./snap kit`: every control in every state that holds still, laid out as the
//! React reference page they were measured on.

use rune::{El, Side, TextEdit, Tx, col, el, icon, row};
use ui_base::icons::lucide;
use ui_base::kit::{
    Alert, Button, Dialog, Input, Segment, Size, Tip, Tips, Variant, digit_caps, fold, icon_toggle, kbd, segmented,
    shortcut_keys, spinner, switch, switch_disabled, tab_button, truncated,
};
use ui_base::{App, Shortcut, hint, snapshot, type_};

const PAGE: (f32, f32) = (1200.0, 800.0);
const VARIANTS: [Variant; 5] = [
    Variant::Default,
    Variant::Outline,
    Variant::Secondary,
    Variant::Ghost,
    Variant::Destructive,
];

fn main() {
    snapshot::run(&[
        ("buttons", |app| app.stage(PAGE, buttons)),
        ("states", |app| app.stage(PAGE, states)),
        ("fields", |app| typed(app, fields)),
        ("alerts", |app| app.stage(PAGE, alerts)),
        ("dialog", |app| typed(app, dialog)),
        ("held", |app| app.stage(PAGE, held)),
        ("alert", |app| app.stage(PAGE, alert)),
        ("quit", |app| app.stage(PAGE, quit)),
        ("tooltips", |app| app.stage(PAGE, tooltips)),
        ("truncated", |app| app.stage(PAGE, cut)),
    ]);
}

fn typed(app: &mut App, draw: fn(&App) -> El) {
    app.part_mut::<Typed>();
    app.stage(PAGE, draw);
}

fn page(app: &App) -> El {
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(8.0)
        .items_start()
        .fill(app.look().sheet())
}

fn line(children: impl IntoIterator<Item = El>) -> El {
    row().h(40.0).gap(12.0).items_center().children(children)
}

fn buttons(app: &App) -> El {
    let look = app.look();
    let line_of = |v: Variant| {
        let new = |name: &str| Button::new(format!("{v:?}/{name}")).variant(v);
        let sizes = [Size::Xs, Size::Sm, Size::Default];
        let plain = sizes.map(|s| new(&format!("{s:?}")).size(s).label("Merge"));
        let start = sizes.map(|s| {
            new(&format!("{s:?}/start"))
                .size(s)
                .icon_start(&lucide::PLAY)
                .label("Run")
        });
        let end = sizes.map(|s| {
            new(&format!("{s:?}/end"))
                .size(s)
                .label("More")
                .icon_end(&lucide::CHEVRON_DOWN, 1.0)
        });
        let undo = new("undo").size(Size::Sm).icon(&lucide::UNDO2).label("Undo");
        let square = [Size::IconXs, Size::IconSm, Size::Icon]
            .map(|s| new(&format!("{s:?}")).size(s).icon(&lucide::X).name("Close"));
        let off = new("off").label("Off").disabled(true);
        let all = plain.into_iter().chain(start).chain(end).chain([undo]).chain(square);
        line(all.chain([off]).map(|b| b.build(look)))
    };
    page(app).children(VARIANTS.map(line_of))
}

/// Drive it with `--script` for the hover and focus columns.
fn states(app: &App) -> El {
    let look = app.look();
    let line_of = |v: Variant| {
        let new = |name: &str| Button::new(format!("{v:?}/{name}")).variant(v).label("Merge");
        let off = new("disabled").disabled(true).build(look);
        let on = [
            new("rest").build(look),
            new("hover").build(look),
            new("focus").build(look),
            new("active").build(look),
            new("open").menu_open(true).build(look),
            new("open hover").menu_open(true).build(look),
        ];
        line(on.map(|e| e.on_press(shut)).into_iter().chain([off]))
    };
    page(app).children(VARIANTS.map(line_of)).child(line([
        Button::action("danger", "Delete worktree")
            .variant(Variant::Danger)
            .build(look),
        Button::cancel("cancel", "Cancel").build(look),
    ]))
}

fn fields(app: &App) -> El {
    let look = app.look();
    let typed = app.part::<Typed>().unwrap();
    let field = |key: &str, f: fn(Input) -> Input| {
        let e = Input::new(key, &typed.repo, "Search");
        let e = f(e).build(look, |e| e.on_edit(|app: &mut App| &mut app.part_mut::<Typed>().repo));
        e.w(200.0)
    };
    // A buffer once masked is masked wherever it is drawn, so this has its own.
    let secret = Input::new("secret", &typed.key, "Search")
        .secure()
        .build(look, |e| e.on_edit(|app: &mut App| &mut app.part_mut::<Typed>().key))
        .w(200.0);
    let empty = Input::new("rest", &typed.none, "Search")
        .build(look, |e| e.on_edit(|app: &mut App| &mut app.part_mut::<Typed>().none))
        .w(200.0);
    let chord = |ids: &[Shortcut]| shortcut_keys(look, &hint(app, ids));
    let ink = look.c.foreground;
    let glyph = |i| icon(i, 14.0);
    let tabs = [("Changes", true), ("Files", false), ("Docs", false), ("Terminal", true)];
    page(app)
        .child(
            row()
                .gap(12.0)
                .children([empty, field("value", |i| i), field("focus", |i| i)]),
        )
        .child(row().gap(12.0).children([
            field("disabled", |i| i.disabled(true)),
            field("invalid", |i| i.invalid(true)),
            secret,
            field("code", |i| i.center()),
            field("plain", |i| i.plain()),
        ]))
        .child(line([
            switch(look, "off", "Off", false),
            switch(look, "on", "On", true),
            switch_disabled(look, "stuck", "Stuck", true),
            switch(look, "last", "Last", true),
            spinner(12.0, ink),
            spinner(14.0, ink),
            spinner(16.0, ink),
        ]))
        .child(line([
            segmented(
                look,
                "mode3",
                "Mode",
                ["Light", "Dark", "System"].map(Segment::new).into(),
                Some(typed.mode),
                |i, e| e.on_press(move |app: &mut App, _: &mut Tx| app.part_mut::<Typed>().mode = i),
            ),
            segmented(
                look,
                "mode2",
                "Mode",
                ["Light", "Dark"].map(Segment::new).into(),
                Some(1),
                |_, e| e,
            ),
            segmented(
                look,
                "view",
                "View",
                vec![
                    Segment::content("Split", glyph(&lucide::COLUMNS2)),
                    Segment::content("Rows", glyph(&lucide::ROWS3)),
                ],
                Some(0),
                |_, e| e,
            ),
        ]))
        .child(line([
            icon_toggle(
                look,
                "diff",
                &[("Split", &lucide::COLUMNS2), ("Unified", &lucide::ROWS3)],
                0,
                |_, e| e,
            ),
            icon_toggle(
                look,
                "doc",
                &[("Read", &lucide::EYE), ("Edit", &lucide::PENCIL)],
                1,
                |_, e| e,
            ),
        ]))
        .child(line(tabs.map(|(name, on)| tab_button(look, name, name, on))))
        .child(line(
            [kbd(look, "⌘"), kbd(look, "Shift"), kbd(look, "K")]
                .into_iter()
                .chain([row().gap(4.0).children([kbd(look, "esc"), kbd(look, "esc")])])
                .chain(chord(&[Shortcut::SessionPrev, Shortcut::SessionNext]))
                .chain(chord(&[Shortcut::TabPrev, Shortcut::TabNext]))
                .chain(chord(&[Shortcut::ModelNext, Shortcut::PanelToggle]))
                .chain(shortcut_keys(look, &digit_caps(&["Ctrl".into()], 9, None)))
                .chain(shortcut_keys(look, &digit_caps(&["Alt".into()], 10, None)))
                .chain(shortcut_keys(look, &digit_caps(&["Ctrl".into()], 9, Some(3))))
                .chain(shortcut_keys(look, &fold(&[]))),
        ))
}

/// What the fields hold.
struct Typed {
    mode: usize,
    none: TextEdit,
    repo: TextEdit,
    host: TextEdit,
    key: TextEdit,
}

impl Default for Typed {
    fn default() -> Self {
        Typed {
            mode: 0,
            none: TextEdit::default(),
            repo: TextEdit::new("acme/app"),
            host: TextEdit::new("root@203.0.113.7"),
            key: TextEdit::new("acme/app"),
        }
    }
}

fn alerts(app: &App) -> El {
    let look = app.look();
    let boxes = [
        Alert::new("Worktree kept").description("calm-owl still has 3 files nobody committed."),
        Alert::new("Ready to merge")
            .icon(&lucide::PLAY)
            .description("Add the kit controls and every state they have, in each palette."),
        Alert::new("Settled"),
    ];
    page(app).children(boxes.map(|a| el().w(320.0).child(a.build(look))))
}

/// Whether a dialog's scene has had its answer.
#[derive(Default)]
struct Shut(bool);

fn shut(app: &mut App, _: &mut Tx) {
    app.part_mut::<Shut>().0 = true;
}

fn ask(app: &App, dialog: impl FnOnce(&mut Vec<El>)) -> El {
    if !app.part::<Shut>().is_some_and(|s| s.0) {
        app.float(dialog);
    }
    page(app)
}

fn dialog(app: &App) -> El {
    let look = app.look();
    let host = &app.part::<Typed>().unwrap().host;
    let edit = |e: El| e.on_edit(|app: &mut App| &mut app.part_mut::<Typed>().host);
    ask(app, |layer| {
        Dialog::new("connect", "Connect a server")
            .description("Dray reaches it over SSH, with the key this machine already uses.")
            .child(Input::new("host", host, "Host").build(look, edit))
            .footer([
                Button::new("no").variant(Variant::Ghost).label("Cancel").build(look),
                Button::new("yes").label("Connect").build(look),
            ])
            .build(look, layer, shut)
    })
}

fn held(app: &App) -> El {
    ask(app, |layer| {
        Dialog::new("install", "Installing Dray")
            .description("This takes a minute.")
            .no_cross()
            .held()
            .build(app.look(), layer, shut)
    })
}

fn alert(app: &App) -> El {
    let look = app.look();
    ask(app, |layer| {
        Dialog::alert("delete", "Delete this worktree?")
            .description("3 uncommitted files will be deleted with calm-owl and its branch.")
            .footer([
                Button::cancel("no", "Cancel").build(look).on_press(shut),
                Button::action("yes", "Delete worktree")
                    .variant(Variant::Danger)
                    .build(look)
                    .on_press(shut),
            ])
            .build(look, layer, shut)
    })
}

fn quit(app: &App) -> El {
    let look = app.look();
    ask(app, |layer| {
        Dialog::alert("quit", "Quit Dray?")
            .description("Sessions keep running in the background. Quit completely stops them too.")
            .footer_start(
                Button::action("stop", "Quit completely")
                    .variant(Variant::Ghost)
                    .muted()
                    .ink(look.c.destructive)
                    .build(look)
                    .hover_fill(rune::Color::TRANSPARENT)
                    .px(2.0)
                    .on_press(shut),
            )
            .footer([
                Button::cancel("no", "Cancel")
                    .autofocus(false)
                    .build(look)
                    .on_press(shut),
                Button::action("yes", "Quit").autofocus(true).build(look).on_press(shut),
            ])
            .build(look, layer, shut)
    })
}

/// Every tooltip at once, each on a state of its own that says it is up.
fn tooltips(app: &App) -> El {
    let look = app.look();
    let keys = |ids: &[Shortcut]| hint(app, ids);
    let tabs = [Shortcut::PanelTabPrev, Shortcut::PanelTabNext];
    let refresh = || Tip::new("Refresh").keys(keys(&[Shortcut::PanelRefresh]));
    let tips = [
        Tip::new("Refresh"),
        Tip::new("Toggle Panel").keys(keys(&[Shortcut::PanelToggle])),
        Tip::empty().keys(keys(&tabs)),
        Tip::empty().keys(keys(&tabs)).words("or swipe the panel"),
        Tip::new("Sensitive. It can be replaced or removed, never shown. A name long enough to need another line."),
        Tip::empty().line("Build the app").line("Run the tests"),
        Tip::empty()
            .title("worktree-ivory-topaz-lagoon")
            .line("Worktree · click to copy"),
    ];
    let below = tips.into_iter().enumerate().map(|(i, tip)| {
        let at = (200.0, 16.0 + 80.0 * i as f32);
        (format!("tip{i}"), at, tip.side(Side::Bottom))
    });
    let sides = [Side::Left, Side::Right, Side::Top].into_iter().enumerate();
    let sides = sides.map(|(i, side)| {
        let at = (600.0, 60.0 + 80.0 * i as f32);
        (format!("side{i}"), at, refresh().side(side))
    });
    let hang = |(key, (x, y), tip): (String, (f32, f32), Tip)| {
        let mut up = Tips::default();
        up.hover(&key, true, None);
        let trigger = Button::new(&key)
            .label("Trigger")
            .variant(Variant::Outline)
            .size(Size::Sm)
            .build(look);
        let mut hung = el();
        app.float(|layer| hung = tip.build(look, &up, layer, &key, trigger, |app: &mut App| app.part_mut()));
        row().absolute(x, y).child(hung)
    };
    let all: Vec<El> = below.chain(sides).map(hang).collect();
    page(app).child(el().absolute(0.0, 0.0).w_full().h(600.0).children(all))
}

fn cut(app: &App) -> El {
    let ink = app.look().c.foreground;
    let name = "worktree-ivory-topaz-lagoon-and-more";
    let long = "worktree-ivory-topaz-lagoon-and-more-and-more-and-more";
    let words = |e: El| e.font(type_::UI).color(ink).w_full();
    page(app).child(
        col()
            .w(160.0)
            .child(words(truncated(name, 1)))
            .child(words(truncated(long, 2))),
    )
}

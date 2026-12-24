use rune::{Cursor, El, GridTrack, Side, Tx, col, el, icon, row, text};
use ui_base::kit::{At, Button, Entry, Item, Look, Menu, Size, Variant};
use ui_base::{App, fade, icons::dray, icons::lucide, island as shared, type_};

use super::{back, front, key, keys, pictures, pref, recorder, save, set_enabled, set_key};
use crate::rows::{body, card, heading, note, notes, row_title, section, segmented_radio, setting_row, switch_row};
use crate::{Os, os};

const KEYS_MENU: &str = "island/key";

/// The tab's body.
pub fn draw(app: &App) -> El {
    // Mounts as the page or its window comes to the front, and goes as either leaves it.
    let front = app.window.get().focused.then(|| {
        el().key("island/front")
            .absolute(0.0, 0.0)
            .on_mount(|app: &mut App, _: &mut Tx| front(app))
            .on_unmount(|app: &mut App, _: &mut Tx| back(app))
    });
    let look = app.look();
    let mac = os(app) == Os::Mac;
    let on = shared::enabled(app);
    let is = |name, value| pref(app, name) == Some(value);

    let power = switch_row(
        look,
        "island/on",
        &dray::TOGGLE,
        "Dray Island",
        on,
        None,
        |app, on, _| set_enabled(app, on),
    );
    // The Linux and Windows island opens on one tap, two opening it listening,
    // and takes its screenshot on Super/Win+Shift+2: neither is a pick there.
    let taps = mac.then(|| {
        let taps = [("single", "Single tap"), ("double", "Double tap")];
        let at = if is("island.tap", "double") { "double" } else { "single" };
        let pick = |app: &mut App, tap: &'static str, _: &mut Tx| save(app, "island.tap", tap);
        let control = segmented_radio(look, "island/tap", "Open with", &taps, at, false, pick);
        setting_row(
            look,
            &dray::POINTER,
            row_title(look, "Open with", false),
            None,
            [control],
        )
    });
    let hold = switch_row(
        look,
        "island/hold",
        &dray::MICROPHONE,
        "Hold to talk, release to send",
        is("island.hold", "on"),
        None,
        |app, on, _| save(app, "island.hold", if on { "on" } else { "off" }),
    );
    let capture = mac.then(|| recorder::draw(app, on && is("island.captureTaken", "1")));

    let hang = if mac {
        "Hanging from the notch."
    } else {
        "At the top of the screen."
    };
    let sit = if mac {
        "Above the Dock."
    } else {
        "At the bottom of the screen."
    };
    let places = [
        (
            "notch",
            if mac { "Notch" } else { "Top" },
            hang,
            pictures::position(look, false),
        ),
        ("bottom", "Bottom", sit, pictures::position(look, true)),
    ];
    let place = if is("island.placement", "bottom") {
        "bottom"
    } else {
        "notch"
    };
    let layouts = [
        (
            "compact",
            "Compact",
            "The orb beside the input.",
            pictures::layout(false),
        ),
        (
            "expanded",
            "Expanded",
            "The orb alone, the input under it.",
            pictures::layout(true),
        ),
    ];
    let layout = if is("island.mode", "compact") {
        "compact"
    } else {
        "expanded"
    };
    let messages = switch_row(
        look,
        "island/messages",
        &dray::CHAT,
        "Messages",
        !is("island.transcript", "hidden"),
        None,
        |app, on, _| save(app, "island.transcript", if on { "shown" } else { "hidden" }),
    );
    let pinch = "Pinch the island to hide messages, spread two fingers to bring them back";

    body([
        card(look, [power]),
        card(
            look,
            [shortcut(app)].into_iter().chain(taps).chain([hold]).chain(capture),
        ),
        section(
            heading(look, "Position"),
            None,
            card(
                look,
                [picture_radio(look, "island.placement", "Position", places, place)],
            ),
        ),
        section(
            heading(look, "Layout"),
            None,
            card(
                look,
                [picture_radio(look, "island.mode", "Layout", layouts, layout), messages],
            ),
        ),
        notes(
            [note(
                look,
                &lucide::MOUSE_POINTER2,
                "Right-click the island to change these from the island itself",
            )]
            .into_iter()
            .chain(mac.then(|| note(look, &lucide::SCAN, pinch))),
        ),
    ])
    .children(front)
}

/// The key that opens the island, and its menu.
fn shortcut(app: &App) -> El {
    let look = app.look();
    let at = key(app);
    let open = app.menu(KEYS_MENU).is_some();
    let name = keys(os(app)).into_iter().find(|k| k.0 == at).map_or("", |k| k.1);
    let trigger = Button::new(KEYS_MENU)
        .label(name)
        .name("Shortcut")
        .trailing(chevron(look))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .menu_open(open)
        .build(look)
        .on_press(|app: &mut App, _: &mut Tx| {
            app.open_menu(KEYS_MENU, At::Key(KEYS_MENU.into(), Side::Bottom));
        });
    if let Some(menu) = app.menu(KEYS_MENU) {
        let item = |(value, label): (&'static str, &str)| -> Entry<App> {
            Item::new(label)
                .checked(value == at)
                .on_select(move |app: &mut App, _: &mut Tx| set_key(app, value))
                .into()
        };
        let entries = keys(os(app)).into_iter().map(item).collect();
        app.float(|layer| {
            Menu::new("island/keys", menu.at.clone(), entries).align_end().build(
                look,
                layer,
                |app: &mut App, _: &mut Tx| app.menu = None,
            );
        });
    }
    setting_row(
        look,
        &dray::KEYBOARD,
        row_title(look, "Shortcut", false),
        None,
        [trigger],
    )
}

/// A picker's 12px chevron, at 60%.
pub fn chevron(look: &Look) -> El {
    icon(&lucide::CHEVRON_DOWN, 12.0).color(fade(look.c.foreground, 0.6))
}

/// A pick drawn as pictures rather than words, since "Compact" or "Bottom" says
/// little until it is seen.
fn picture_radio(
    look: &Look,
    pref: &'static str,
    name: &str,
    options: [(&'static str, &str, &str, El); 2],
    value: &str,
) -> El {
    let c = &look.c;
    let cell = |(id, label, hint, picture): (&'static str, &str, &str, El)| {
        let on = id == value;
        let pick = move |app: &mut App, _: &mut Tx| save(app, pref, id);
        // Rune has no outline for a hovered group, so this border stands in for it.
        let edge = (!on).then(|| {
            row()
                .pin(Some(-3.0), Some(-3.0), Some(-3.0), Some(-3.0))
                .radius(23.0)
                .border(1.0, rune::Color::TRANSPARENT)
                .group_border(c.border)
        });
        // Laid over the picture, whose square corners would cut into a ring drawn under it.
        let radio = row()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .key(format!("{pref}/{id}"))
            .role("radio")
            .label(label)
            .description(hint)
            .checked(on)
            .radius(20.0)
            .focus_ring(2.0, 2.0, c.ring)
            .on_press(pick);
        // The picked one wears the ring, as a theme swatch does, and the keyboard's takes its place.
        let radio = if on {
            radio.outline(2.0, 2.0, c.foreground)
        } else {
            radio
        };
        let framed = col().w_full().child(picture).children(edge).child(radio);
        let words = if on {
            text(label).font(type_::medium(type_::UI)).color(c.foreground)
        } else {
            text(label).font(type_::UI).color(c.muted_foreground)
        };
        let words = row()
            .px(4.0)
            .gap(6.0)
            .items_center()
            .children(on.then(|| icon(&lucide::CHECK, 14.0).color(c.accent_add)))
            .child(words);
        col()
            .min_w(0.0)
            .gap(8.0)
            .role("none")
            .cursor(Cursor::Pointer)
            .hover_group_pointer()
            .child(framed)
            .child(words)
            .focusable(false)
            .on_press(pick)
    };
    row()
        .key(pref)
        .role("radiogroup")
        .label(name)
        .focus_group()
        .w_full()
        .padding(8.0)
        .gap(8.0)
        .grid_columns(&[GridTrack::new(0.0, 1.0); 2])
        .children(options.into_iter().map(cell))
}

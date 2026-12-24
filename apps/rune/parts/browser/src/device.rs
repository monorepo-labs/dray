//! Laying the page out at a device's size: the menu, the bar under the toolbar,
//! and the frame a fixed size is drawn in.

use rune::{Color, El, Key, Shadow, TextEdit, TextStyle, row, text, text_input};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Entry, Item, Size, Variant};
use ui_base::theme::Theme;
use ui_base::{App, fade, radius, type_};

use crate::calls::{self, web};
use crate::chrome::{tool, tool_wash};
use crate::web::{Device, Pane, Viewport, Web};

const PRESETS: [(&str, &str, u32, u32); 11] = [
    ("iphone-se", "iPhone SE", 375, 667),
    ("iphone-15", "iPhone 15", 393, 852),
    ("pixel-8", "Pixel 8", 412, 915),
    ("ipad-mini", "iPad Mini", 768, 1024),
    ("ipad-air", "iPad Air", 820, 1180),
    ("laptop", "Laptop", 1280, 800),
    ("desktop", "Desktop", 1440, 900),
    ("macbook-pro-14", "MacBook Pro 14", 1512, 982),
    ("macbook-pro-16", "MacBook Pro 16", 1728, 1117),
    ("1080p", "1080p", 1920, 1080),
    ("4k", "4K", 3840, 2160),
];

/// What Responsive's own size is filed under.
const RESPONSIVE: &str = "responsive";

fn presets() -> impl Iterator<Item = Device> {
    PRESETS.iter().map(|&(id, label, width, height)| Device {
        id: id.into(),
        label: label.into(),
        width,
        height,
    })
}

/// The device menu's rows: Default, Responsive, the presets, then the saved ones.
pub fn entries(app: &App, session: &str, viewport: Option<&Viewport>, responsive: bool) -> Vec<Entry<App>> {
    let value = match viewport {
        Some(v) => v.preset.as_str(),
        None if responsive => RESPONSIVE,
        None => "default",
    };
    let of = session.to_string();
    let plain = of.clone();
    let mut rows: Vec<Entry<App>> = vec![
        Item::new("Default")
            .checked(value == "default")
            .on_select(move |app: &mut App, _| resize(app, &plain, None))
            .into(),
    ];
    // The one in use keeps a size typed or turned since.
    let (fluid, same) = (of.clone(), value == RESPONSIVE);
    rows.push(
        Item::new("Responsive")
            .checked(value == RESPONSIVE)
            .on_select(move |app: &mut App, _| {
                if !same {
                    web(app).set_responsive(&fluid);
                    refill(app, &fluid);
                }
            })
            .into(),
    );
    let row = |d: Device| {
        let (of, same) = (of.clone(), value == d.id);
        let viewport = Viewport {
            preset: d.id.clone(),
            width: d.width,
            height: d.height,
        };
        Entry::from(Item::new(d.label).checked(same).on_select(move |app: &mut App, _| {
            if !same {
                resize(app, &of, Some(viewport.clone()));
            }
        }))
    };
    rows.extend(presets().map(&row));
    let saved = calls::devices(app);
    if !saved.is_empty() {
        rows.push(Item::new("Saved").disabled(true).into());
    }
    rows.extend(saved.into_iter().map(row));
    rows
}

fn resize(app: &mut App, session: &str, viewport: Option<Viewport>) {
    web(app).set_viewport(session, viewport);
    refill(app, session);
}

/// Puts the page's size in the bar's fields: a typed size landing, or the pane
/// resizing, moves them with it.
fn refill(app: &mut App, session: &str) {
    let w = web(app);
    let (width, height) = size(w, session);
    if w.sizes.of != session {
        w.sizes.of = session.into();
        w.sizes.name = TextEdit::default();
    }
    w.sizes.width = TextEdit::new(width.to_string());
    w.sizes.height = TextEdit::new(height.to_string());
}

fn size(w: &Web, session: &str) -> (u32, u32) {
    w.viewport(session).map_or(w.sizes.room, |v| (v.width, v.height))
}

/// Notes the page's room in page pixels, which the app's own zoom scales, and which Responsive shows until a size is typed.
pub fn room(app: &mut App, session: &str, width: f32, height: f32) {
    let zoom = app.zoom() as f32;
    let room = ((width * zoom).round() as u32, (height * zoom).round() as u32);
    if web(app).sizes.room != room {
        web(app).sizes.room = room;
        if web(app).viewport(session).is_none() {
            refill(app, session);
        }
    }
}

/// A typed size, clamped, or `fallback` where the field holds no number.
fn clamp_size(raw: &str, fallback: u32) -> u32 {
    let n = raw.trim().parse::<f64>().unwrap_or(0.0).round();
    if n == 0.0 || n.is_nan() {
        return fallback;
    }
    n.clamp(200.0, 4000.0) as u32
}

fn typed(w: &Web, session: &str) -> (u32, u32) {
    let (width, height) = size(w, session);
    (
        clamp_size(&w.sizes.width.text, width),
        clamp_size(&w.sizes.height.text, height),
    )
}

/// On blur and Enter, not per keystroke: clamped then, the "1" of "1200" became
/// 200 before the rest could be typed.
fn commit(app: &mut App, session: &str) {
    let w = web(app);
    let (width, height) = typed(w, session);
    if (width, height) != size(w, session) {
        let preset = RESPONSIVE.into();
        w.set_viewport(session, Some(Viewport { preset, width, height }));
    }
    refill(app, session);
}

fn save(app: &mut App, session: &str) {
    let typed = typed(web(app), session);
    let name = std::mem::take(&mut web(app).sizes.name).text.clone();
    calls::save_device(app, session, &name, typed);
    refill(app, session);
}

/// The bar under the toolbar, for as long as a size or Responsive is picked.
pub fn bar(app: &App, session: &str) -> Option<El> {
    let w = app.part::<Web>()?;
    let look = app.look();
    let viewport = w.viewport(session);
    match viewport {
        Some(v) if v.preset != RESPONSIVE => Some(size_bar(app, look, w, session, v)),
        None if !w.responsive.contains(session) => None,
        _ => Some(save_bar(look, w, session)),
    }
}

fn bar_row(look: &Theme, key: String) -> El {
    row()
        .key(key)
        .h(32.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .fill(look.c.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], look.c.border)
}

fn small(look: &Theme, key: String, label: &str, ink: Color) -> El {
    let style = TextStyle {
        line_height: 20.0,
        ..TextStyle::new(12.8, 500.0)
    };
    Button::new(key)
        .name(label)
        .leading(text(label.to_string()).font(style).color(ink))
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
        .h(24.0)
        .hover_fill(tool_wash(look))
}

fn close(look: &Theme, session: &str) -> El {
    let of = session.to_string();
    tool(look, format!("size/{session}/close"), "Close", &lucide::X, false)
        .ml(0.0)
        .help("Close")
        .on_press(move |app: &mut App| resize(app, &of, None))
}

/// Responsive mode's bar: the page's size, editable, and Save to keep it as a
/// device under a name, or under the size itself.
fn save_bar(look: &Theme, w: &Web, session: &str) -> El {
    let (width, height) = size(w, session);
    let held = w.sizes.of == session;
    let field = |name: &'static str, edit: &TextEdit, value: u32, pick: fn(&mut Web) -> &mut TextEdit| {
        let fresh = TextEdit::new(value.to_string());
        let (blur, enter) = (session.to_string(), session.to_string());
        let input = text_input(if held { edit } else { &fresh }, type_::UI.mono())
            .key(format!("size/{session}/{name}/text"))
            .single_line()
            .font_features([(*b"tnum", 1)])
            .color(look.c.foreground)
            .label(name)
            .grow(1.0)
            .no_focus_ring()
            .on_edit(move |app: &mut App| pick(web(app)))
            .on_focus_change(move |app: &mut App, on, _| {
                if !on {
                    commit(app, &blur);
                }
            })
            .on_input_key(move |app: &mut App, key, _| {
                let by = match key.key {
                    Key::Up => 1.0,
                    Key::Down => -1.0,
                    _ => return key.key == Key::Escape,
                };
                let edit = pick(web(app));
                let typed = edit.text.trim().parse::<f64>().unwrap_or(0.0);
                *edit = TextEdit::new((typed + by).to_string());
                true
            })
            .on_submit(move |app: &mut App, _| commit(app, &enter));
        boxed(look, format!("size/{session}/{name}"), 64.0, input)
    };
    let (enter, press, mounted) = (session.to_string(), session.to_string(), session.to_string());
    let name = text_input(&w.sizes.name, type_::UI)
        .key(format!("size/{session}/name/text"))
        .single_line()
        .color(look.c.foreground)
        .placeholder("Name (optional)", fade(look.c.foreground, 0.5))
        .label("Name")
        .grow(1.0)
        .no_focus_ring()
        .on_edit(|app: &mut App| &mut web(app).sizes.name)
        .on_input_key(|_: &mut App, key, _| key.key == Key::Escape)
        .on_submit(move |app: &mut App, _| save(app, &enter));
    bar_row(look, format!("size/{session}"))
        .on_mount(move |app: &mut App, _| refill(app, &mounted))
        .child(field("Width", &w.sizes.width, width, |w| &mut w.sizes.width))
        .child(text("×").font(type_::UI).color(look.c.muted_foreground))
        .child(field("Height", &w.sizes.height, height, |w| &mut w.sizes.height))
        .child(
            boxed(look, format!("size/{session}/name"), 128.0, name)
                .shrink()
                .min_w(0.0),
        )
        .child(
            small(look, format!("size/{session}/save"), "Save", look.c.foreground)
                .on_press(move |app: &mut App| save(app, &press)),
        )
        .child(crate::start::push(6.0))
        .child(close(look, session))
}

fn boxed(look: &Theme, key: String, width: f32, input: El) -> El {
    row()
        .key(key)
        .w(width)
        .h(24.0)
        .px(8.0)
        .items_center()
        .radius(radius::MD)
        .fill(if look.dark { look.c.background } else { look.c.raised })
        .focus_within_ring(1.0, 0.0, look.c.ring)
        .child(input)
}

/// The device in use: its name, its size, rotate, and delete for a saved one.
fn size_bar(app: &App, look: &Theme, w: &Web, session: &str, v: &Viewport) -> El {
    let own = calls::devices(app).into_iter().find(|d| d.id == v.preset);
    let ink = look.c.foreground;
    let key = |name: &str| format!("size/{session}/{name}");
    // Keyed on the device too, so a delete question never carries to another.
    let bar_key = format!("size/{session}/{}", v.preset);
    let bar =
        bar_row(look, bar_key.clone()).on_unmount(|app: &mut App, _: &mut rune::Tx| web(app).sizes.deleting = None);
    if let Some(own) = own.as_ref().filter(|_| w.sizes.deleting.as_ref() == Some(&bar_key)) {
        let id = own.id.clone();
        let red = look.c.destructive;
        let delete = small(look, key("delete-yes"), "Delete", red).hover_fill(fade(red, 0.1));
        let asked = format!("Delete “{}”?", own.label);
        return bar
            .child(text(asked).font(type_::UI).color(ink).truncate().shrink().min_w(0.0))
            .child(crate::start::push(6.0))
            .child(delete.on_press(move |app: &mut App| calls::remove_device(app, &id)))
            .child(
                small(look, key("delete-no"), "Cancel", ink).on_press(|app: &mut App| web(app).sizes.deleting = None),
            );
    }
    let label = presets()
        .find(|d| d.id == v.preset)
        .or_else(|| own.clone())
        .map(|d| d.label);
    let (of, turned) = (
        session.to_string(),
        Viewport {
            width: v.height,
            height: v.width,
            ..v.clone()
        },
    );
    let cancel = key("delete-no");
    bar.children(label.map(|l| text(l).font(type_::UI).color(ink).truncate().shrink().min_w(0.0)))
        .child(
            text(format!("{} × {}", v.width, v.height))
                .font(type_::UI.mono())
                .font_features([(*b"tnum", 1)])
                .color(look.c.muted_foreground),
        )
        .child(
            tool(look, key("rotate"), "Rotate", &lucide::ROTATE_CCW, false)
                .help("Rotate")
                .on_press(move |app: &mut App| resize(app, &of, Some(turned.clone()))),
        )
        .children(own.map(|own| {
            tool(
                look,
                key("delete"),
                &format!("Delete {}", own.label),
                &lucide::TRASH2,
                false,
            )
            .help("Delete this size")
            .on_press(move |app: &mut App, tx: &mut rune::Tx| {
                web(app).sizes.deleting = Some(bar_key.clone());
                tx.focus_when_shown(cancel.clone(), false);
            })
        }))
        .child(crate::start::push(6.0))
        .child(close(look, session))
}

/// The page at a fixed size, centred at the top and clamped to the stage on both
/// axes: never scrolled, never scaled. A size is in page pixels, so `zoom`, the
/// app's own, comes back off it.
pub fn framed(look: &Theme, v: &Viewport, zoom: f32, page: El) -> El {
    let ring = Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: look.c.border,
        inset: false,
    };
    row()
        .w_full()
        .h_full()
        .padding(12.0)
        .items_start()
        .justify_center()
        .fill(look.c.raised)
        .clip_rounded(0.0)
        .child(
            row()
                .w(v.width as f32 / zoom)
                .max_w_full()
                .h(v.height as f32 / zoom)
                .max_h_full()
                .radius(radius::SM)
                .fill(Color::TRANSPARENT)
                .box_shadow(ring)
                .child(page),
        )
}

/// Keeps the pane's room up to date, on the element the page is drawn in.
pub fn measured(e: El, pane: &Pane) -> El {
    let of = pane.session.clone();
    if pane.tab.is_some() {
        return e;
    }
    e.on_layout(move |app: &mut App, [_, _, w, h]: [f32; 4]| room(app, &of, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_size_is_clamped_or_left() {
        for (raw, want) in [
            ("1200", 1200),
            ("1", 200),
            ("9999", 4000),
            ("-5", 200),
            ("", 640),
            ("0", 640),
            ("wide", 640),
            ("375.6", 376),
        ] {
            assert_eq!(clamp_size(raw, 640), want, "{raw}");
        }
    }

    fn app() -> App {
        let mut app = App::bare();
        room(&mut app, "s", 900.0, 600.4);
        app
    }

    #[test]
    fn responsive_shows_the_room_until_a_size_is_typed() {
        let mut app = app();
        web(&mut app).set_responsive("s");
        refill(&mut app, "s");
        assert_eq!(web(&mut app).sizes.height.text, "600");
        room(&mut app, "s", 800.0, 600.0);
        assert_eq!(web(&mut app).sizes.width.text, "800");
        commit(&mut app, "s");
        assert_eq!(web(&mut app).viewport("s"), None);
        web(&mut app).sizes.width = TextEdit::new("50");
        commit(&mut app, "s");
        let w = web(&mut app);
        let kept = w.viewport("s").map(|v| (v.preset.as_str(), v.width, v.height));
        assert_eq!(kept, Some(("responsive", 200, 600)));
        assert_eq!(w.sizes.width.text, "200");
    }

    #[test]
    fn the_room_is_in_page_pixels() {
        let mut app = App::bare();
        app.prefs.set("ade.zoom", 1.15);
        let zoom = app.zoom() as f32;
        assert!(zoom > 1.0);
        room(&mut app, "s", 800.0, 600.0);
        let want = ((800.0 * zoom).round() as u32, (600.0 * zoom).round() as u32);
        assert_eq!(web(&mut app).sizes.room, want);
    }

    #[test]
    fn a_name_half_typed_survives_a_size_landing() {
        let mut app = app();
        web(&mut app).set_responsive("s");
        refill(&mut app, "s");
        web(&mut app).sizes.name = TextEdit::new("Kiosk");
        web(&mut app).sizes.width = TextEdit::new("1000");
        commit(&mut app, "s");
        assert_eq!(web(&mut app).sizes.name.text, "Kiosk");
        save(&mut app, "s");
        let saved = calls::devices(&app);
        assert_eq!(
            (saved[0].label.as_str(), saved[0].width, saved[0].height),
            ("Kiosk", 1000, 600)
        );
        assert_eq!(
            web(&mut app).viewport("s").map(|v| v.preset.clone()),
            Some(saved[0].id.clone())
        );
        calls::remove_device(&mut app, &saved[0].id);
        assert_eq!(web(&mut app).viewport("s"), None);
    }

    #[test]
    fn an_unnamed_size_is_saved_under_itself() {
        let mut app = app();
        save(&mut app, "s");
        assert_eq!(calls::devices(&app)[0].label, "900 × 600");
    }
}

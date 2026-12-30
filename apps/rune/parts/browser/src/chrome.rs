//! The row over the page: back, forward, reload, the address and its
//! suggestions, the profile and device menus, and the line a load draws.
//!
//! Coloured the way Chrome does it: the row takes the card, or the page's own
//! colour, and the field is cut into it.

use std::f32::consts::FRAC_PI_2;

use rune::{Align, AnimExt, Color, Curve, Easing, El, Icon, Key, Side, TextEdit, col, el, row, text, text_input};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Entry, Item, Menu, SHADOW_MD, Size, Variant, popover_surface, shadows};
use ui_base::theme::Theme;
use ui_base::{Action, App, fade, radius, type_};

use crate::address::{Visit, bare, normalize};
use crate::calls::{self, web};
use crate::device;
use crate::icons::favicon;
use crate::marks;
use crate::web::{Crawl, OWN, Pane, Tab, Web};

/// A pane's URL field.
pub fn address_key(pane: &Pane) -> String {
    format!("{}/address", pane.key())
}

/// Buttons sit on the card, a step off the ghost hover at best, so theirs is a
/// wash of the ink. In dark mode React's own ghost rule outranks that one.
pub fn tool_wash(look: &Theme) -> Color {
    if look.dark {
        fade(look.c.muted, 0.5)
    } else {
        fade(look.c.foreground, 0.1)
    }
}

/// One of the row's icon buttons.
pub fn tool(look: &Theme, key: String, name: &str, glyph: &'static Icon, disabled: bool) -> El {
    Button::new(key)
        .name(name)
        .icon(glyph)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .disabled(disabled)
        .build(look)
        .hover_fill(tool_wash(look))
}

/// The theme as a page's own colour changes it: its card, and ink that reads on it.
pub fn tint(look: &Theme, [r, g, b]: [u8; 3]) -> Theme {
    let mut look = look.clone();
    let part = |n: u8, share: f32| f32::from(n) * share;
    let dark = part(r, 0.2126) + part(g, 0.7152) + part(b, 0.0722) < 140.0;
    let ink = if dark { Color::WHITE } else { Color::BLACK };
    look.c.card = Color::srgb(u32::from_be_bytes([0, r, g, b]));
    look.c.foreground = ink;
    look.c.muted_foreground = fade(ink, if dark { 0.6 } else { 0.55 });
    look
}

/// The row, and the line under it where an open failed.
pub fn chrome(app: &App, pane: &Pane, tab: Option<&Tab>) -> El {
    let plain = app.look();
    let none = Web::default();
    let w = app.part::<Web>().unwrap_or(&none);
    let colour = tab.and_then(|t| w.colour(t));
    let look = &colour.map_or_else(|| plain.clone(), |c| tint(plain, c));
    let key = |name: &str| format!("{}/{name}", pane.key());
    let loading = tab.is_some_and(|t| t.loading);

    let nav = |name: &str, label: &str, glyph, off: bool, action: &'static str| {
        let pane = pane.clone();
        tool(look, key(name), label, glyph, off).on_press(move |app: &mut App, tx: &mut rune::Tx| {
            let hard = action == "reload" && tx.mods().shift;
            calls::navigate(app, &pane, if hard { "hard_reload" } else { action });
        })
    };
    let mut bar = row()
        .key(key("bar"))
        .h(36.0)
        .px(6.0)
        .gap(2.0)
        .items_center()
        .fill(if tab.is_some() { look.c.card } else { Color::TRANSPARENT })
        // Ink at low opacity: some themes draw their border close to the page.
        .border_sides([0.0, 0.0, 1.0, 0.0], fade(look.c.foreground, 0.1))
        .child(nav(
            "back",
            "Back",
            &lucide::ARROW_LEFT,
            !tab.is_some_and(|t| t.can_go_back),
            "back",
        ))
        .child(nav(
            "forward",
            "Forward",
            &lucide::ARROW_RIGHT,
            !tab.is_some_and(|t| t.can_go_forward),
            "forward",
        ))
        .child(if loading {
            nav("reload", "Stop", &lucide::X, false, "stop")
        } else {
            nav("reload", "Reload", &lucide::ROTATE_CW, tab.is_none(), "reload")
        })
        .child(address(app, look, w, pane, tab.is_some()));
    if pane.tab.is_none() {
        bar = bar
            .children(crate::extensions::offer(app, look, w, &pane.session, tab))
            .children(crate::extensions::pinned(app, look, w, &pane.session, tab))
            .children(crate::extensions::menu(app, look, w, &pane.session, tab))
            .children(profile_menu(app, look, w, &pane.session))
            .child(device_menu(app, look, w, &pane.session, tab.is_none()));
    }
    let tools = pane.clone();
    let outside = tab.map(|t| t.url.clone()).unwrap_or_default();
    bar = bar
        .child(
            tool(look, key("devtools"), "Developer tools", &lucide::BUG, tab.is_none())
                .on_press(move |app: &mut App| calls::dev_tools(app, &tools)),
        )
        .child(
            tool(
                look,
                key("outside"),
                "Open in system browser",
                &lucide::EXTERNAL_LINK,
                tab.is_none(),
            )
            .on_press(move |_: &mut App, tx: &mut rune::Tx| calls::outside(tx, &outside)),
        );
    if let Some(id) = pane.tab {
        let session = pane.session.clone();
        bar = bar.child(tool(look, key("close"), "Close pane", &lucide::X, false).on_press(
            move |app: &mut App, tx: &mut rune::Tx| {
                app.act(Action::ClosePane(session.clone(), format!("page:{id}")), tx)
            },
        ));
    }
    bar = bar.child(load_bar(w, pane, tab.map(|t| t.id), w.loading(pane)));

    col().child(bar).children(w.errors.get(&pane.session).map(|error| {
        row()
            .px(12.0)
            .pb(6.0)
            .fill(if tab.is_some() {
                plain.c.card
            } else {
                Color::TRANSPARENT
            })
            .child(
                text(error.clone())
                    .font(type_::UI)
                    .color(plain.c.destructive)
                    .wrap()
                    .shrink(),
            )
    }))
}

/// Chromium says that a page is loading and not how far along it is, so the
/// line crawls toward 90% and runs to the end when the load stops. Keyed on the
/// tab, so a switch starts its own line rather than finishing another's.
fn load_bar(w: &Web, pane: &Pane, tab: Option<i64>, loading: bool) -> El {
    let key = format!("{}/load/{}", pane.key(), tab.unwrap_or(-1));
    let crawl = w.crawls.get(&key).copied().unwrap_or_default();
    let line = el()
        .key("line")
        .animated_changes()
        .h(2.0)
        .linear_gradient(FRAC_PI_2, [(0.0, Color::srgb(0xa8dde3)), (1.0, Color::srgb(0x4f8fc6))]);
    let line = match (loading, crawl.begun) {
        (true, true) => line
            .animated_width(crawl.width * 0.9, Curve::tween(10.0, Easing::cubic(0.1, 0.7, 0.2, 1.0)))
            .opacity(1.0)
            .opacity_motion(Curve::Instant),
        // Drawn at nothing once, or the crawl starts from where the last ended.
        (true, false) => line
            .animated_width(0.0, Curve::Instant)
            .opacity(1.0)
            .opacity_motion(Curve::Instant),
        (false, _) => line
            .animated_width(crawl.width, Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.58, 1.0)))
            .opacity(0.0)
            .opacity_motion(Curve::tween(0.3, Easing::cubic(0.25, 0.1, 0.25, 1.0)).delay(0.2)),
    };
    let set = move |on: bool| {
        let key = key.clone();
        move |app: &mut App, _: &mut rune::Tx| web(app).crawls.entry(key.clone()).or_default().begun = on
    };
    let watch = loading.then(|| el().key("loading").on_mount(set(true)).on_unmount(set(false)));
    let measured = format!("{}/load/{}", pane.key(), tab.unwrap_or(-1));
    row()
        .key(measured.clone())
        .absolute(0.0, 34.0)
        .w_full()
        .h(2.0)
        .a11y_hidden()
        .on_layout(move |app: &mut App, [_, _, width, _]: [f32; 4]| {
            let crawl = web(app).crawls.entry(measured.clone()).or_default();
            *crawl = Crawl { width, ..*crawl };
        })
        .child(line)
        .children(watch)
}

/// The field a pane edits, filled with what it shows the first time.
fn field<'a>(app: &'a mut App, pane: &Pane) -> &'a mut crate::web::Field {
    let w = web(app);
    let key = pane.key();
    if !w.fields.contains_key(&key) {
        w.fields.insert(key.clone(), Default::default());
        w.sync();
    }
    w.fields.get_mut(&key).expect("just filed")
}

/// Loads what was typed, or a suggestion, where the field stands.
fn go(app: &mut App, pane: &Pane, raw: &str, tx: &mut rune::Tx) {
    let url = normalize(raw);
    if !url.is_empty() {
        let w = web(app);
        let blank = w.blanks(&pane.session).active.filter(|_| pane.tab.is_none());
        let new_tab = w.current(pane).is_none();
        calls::visit(app, pane, &url, new_tab, blank);
    }
    web(app).set_draft(pane, None);
    tx.blur();
}

fn address(app: &App, look: &Theme, w: &Web, pane: &Pane, over_page: bool) -> El {
    let held = w.fields.get(&pane.key());
    let shown = w.draft(pane).unwrap_or_else(|| w.address(pane));
    let fresh = TextEdit::new(shown);
    let edit = held.map_or(&fresh, |f| &f.edit);
    let focused = held.is_some_and(|f| f.focused);
    let matches = w.suggestions(pane);
    if !matches.is_empty() {
        suggestions(
            app,
            look,
            pane,
            &matches,
            held.and_then(|f| f.highlight),
            held.map_or(0.0, |f| f.width),
        );
    }
    let count = matches.len();
    let fill = match over_page {
        // Bare over a page, so the row reads as the page's own.
        true if focused => fade(look.c.foreground, 0.1),
        true => Color::TRANSPARENT,
        // The ramp's clear step below the card differs by mode.
        false if look.dark => look.c.background,
        false => look.c.raised,
    };
    let own = || pane.clone();
    let (bound, typed, pressed, down, focus, sent, wide) = (own(), own(), own(), own(), own(), own(), own());
    let input = text_input(edit, type_::UI.mono())
        .key(address_key(pane))
        .single_line()
        .color(look.c.foreground)
        .placeholder("Search or enter a URL", fade(look.c.foreground, 0.5))
        .label("Search or enter a URL")
        .role("combobox")
        .expanded(count > 0)
        .grow(1.0)
        .no_focus_ring()
        .on_edit(move |app: &mut App| &mut field(app, &bound).edit)
        .on_input_change(move |app: &mut App, _| {
            let f = field(app, &typed);
            (f.highlight, f.dismissed) = (None, false);
            let now = f.edit.text.clone();
            web(app).set_draft(&typed, Some(now));
        })
        .on_input_key(move |app: &mut App, key, _| {
            // Escape has nothing to close, and Rune's own would drop what is typed.
            if count == 0 {
                return key.key == Key::Escape;
            }
            let f = field(app, &pressed);
            match key.key {
                Key::Down => f.highlight = Some(f.highlight.map_or(0, |h| h + 1).min(count - 1)),
                Key::Up => f.highlight = f.highlight.and_then(|h| h.checked_sub(1)),
                Key::Escape => f.dismissed = true,
                _ => return false,
            }
            true
        })
        // A press that brings the focus takes the whole address. Left to Rune, it
        // would put the caret down after the focus had selected it.
        .on_input_press(move |app: &mut App, _, tx: &mut rune::Tx| {
            let fresh = !field(app, &down).focused;
            if fresh {
                tx.focus(address_key(&down), false);
            }
            fresh
        })
        .on_focus_change(move |app: &mut App, on, _| {
            let f = field(app, &focus);
            f.focused = on;
            if on {
                let end = f.edit.text.len();
                f.edit.set_selection(0, end);
                // Read on focus, so a page opened since is in the list next time.
                let pane = focus.clone();
                return calls::read_history(app, &focus.session, move |app, visits| {
                    field(app, &pane).visits = visits;
                });
            }
            f.highlight = None;
            // A page's field goes back to its address; a new tab keeps what was typed.
            if web(app).current(&focus).is_some() {
                web(app).set_draft(&focus, None);
            }
        })
        .on_submit(move |app: &mut App, tx| {
            let w = web(app);
            let list = w.suggestions(&sent);
            let picked = field(app, &sent).highlight.and_then(|i| list.get(i));
            let w = web(app);
            let raw = match picked {
                Some(visit) => visit.url.clone(),
                None => w.draft(&sent).unwrap_or_else(|| w.address(&sent)).to_string(),
            };
            go(app, &sent, &raw, tx);
        });
    row()
        .key(format!("{}/field", pane.key()))
        .h(28.0)
        .grow(1.0)
        .min_w(0.0)
        .px(10.0)
        .items_center()
        .radius(radius::MD)
        .fill(fill)
        .on_layout(move |app: &mut App, [_, _, width, _]: [f32; 4]| field(app, &wide).width = width)
        .child(input)
}

/// The pages this session visited that match what is typed.
fn suggestions(app: &App, look: &Theme, pane: &Pane, list: &[Visit], lit: Option<usize>, width: f32) {
    let ink = look.var("--popover-foreground");
    let rows = list.iter().enumerate().map(|(i, visit)| {
        let (over, pick, url) = (pane.clone(), pane.clone(), visit.url.clone());
        let on = lit == Some(i);
        let ink = if on { look.var("--accent-foreground") } else { ink };
        row()
            .key(visit.url.clone())
            .role("option")
            .focus_selected(on)
            .px(8.0)
            .py(4.0)
            .gap(8.0)
            .items_center()
            .radius(radius::MD)
            .fill(if on { look.var("--accent") } else { Color::TRANSPARENT })
            .child(favicon(app, &visit.favicon, ink))
            .child(
                text(bare(&visit.url))
                    .font(type_::UI.mono())
                    .color(ink)
                    .truncate()
                    .shrink_by(0.0)
                    .max_w_full(),
            )
            .children((!visit.title.is_empty()).then(|| {
                text(visit.title.clone())
                    .font(type_::UI)
                    .color(look.c.muted_foreground)
                    .truncate()
                    .min_w(0.0)
                    .shrink()
            }))
            .on_hover_change(move |app: &mut App, on, _| {
                if on {
                    field(app, &over).highlight = Some(i);
                }
            })
            // Down, not a click: by then the field's blur has closed the list.
            .press_on_down()
            .on_press(move |app: &mut App, tx: &mut rune::Tx| go(app, &pick, &url, tx))
    });
    let list = popover_surface(look, shadows(col(), SHADOW_MD))
        .key(format!("{}/suggestions", pane.key()))
        .role("listbox")
        .w(width)
        .padding(4.0)
        .radius(radius::LG)
        .border(1.0, fade(look.c.foreground, 0.1))
        .children(rows)
        .anchored(format!("{}/field", pane.key()), Side::Bottom, Align::Start, 4.0);
    app.float(|layer| layer.push(list));
}

/// A menu's trigger in the row: lit while its pick is off the usual one.
pub fn picker(look: &Theme, key: &str, name: &str, tip: String, on: bool, disabled: bool, mark: El) -> El {
    let id = key.to_string();
    mark_button(look, key, name, tip, on, disabled, mark)
        .press_on_down()
        .on_press(move |app: &mut App| app.open_menu(&id, At::Key(id.clone(), Side::Bottom)))
}

/// One of the row's buttons whose mark has colours of its own.
pub fn mark_button(look: &Theme, key: &str, name: &str, tip: String, on: bool, disabled: bool, mark: El) -> El {
    let wash = fade(look.c.foreground, 0.1);
    let e = row()
        .key(key)
        .role("button")
        .label(name)
        .size(28.0, 28.0)
        .center()
        .radius(radius::MD)
        .fill(if on { wash } else { Color::TRANSPARENT })
        .hover_fill(wash)
        .child(mark)
        .help(tip)
        .help_side(Side::Top);
    if disabled { e.disabled(true).dim(0.5) } else { e }
}

/// Puts up the menu `id` names, while it is the one open.
pub fn float_menu(app: &App, id: &str, entries: impl FnOnce() -> Vec<Entry<App>>) {
    let Some(open) = app.menu(id) else { return };
    let menu = Menu::new(id, open.at.clone(), entries()).ui_text().auto_width();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// Which profile this session's tabs use. Lit where the session is off what its
/// space or the setting would give it. Open tabs move over and reload.
fn profile_menu(app: &App, look: &Theme, w: &Web, session: &str) -> Option<El> {
    let state = w.profiles.as_ref()?;
    let space = w.spaces.get(session).map(String::as_str);
    let value = state.of(session, space);
    let id = format!("browser/{session}/profile");
    float_menu(app, &id, || {
        let item = |id: &str, name: &str| {
            let (session, pick, same) = (session.to_string(), id.to_string(), id == value);
            Entry::Item(Item::new(name).checked(id == value).on_select(move |app: &mut App, _| {
                // Picked again it would become the task's own pick, over its space's.
                if !same {
                    calls::pick_profile(app, &session, &pick);
                }
            }))
        };
        let named = state.profiles.iter().map(|p| item(&p.id, &p.name));
        named.chain([item(OWN, "This task")]).collect()
    });
    let tip = match state.named(value) {
        Some(p) => format!("Profile: {}", p.name),
        None => "This task's own profile".into(),
    };
    let face = marks::profile(value, 14.0, look.c.foreground);
    Some(picker(
        look,
        &id,
        "Profile",
        tip,
        value != state.usual(space),
        false,
        face,
    ))
}

/// Default clears the size and draws no bar; Responsive fills the pane the same
/// way but puts the bar up, so its size can be saved as a device.
fn device_menu(app: &App, look: &Theme, w: &Web, session: &str, disabled: bool) -> El {
    let viewport = w.viewport(session);
    let responsive = w.responsive.contains(session);
    let id = format!("browser/{session}/device");
    float_menu(app, &id, || device::entries(app, session, viewport, responsive));
    let glyph = rune::icon(&lucide::SMARTPHONE, 14.0).color(look.c.foreground);
    let on = viewport.is_some() || responsive;
    picker(look, &id, "Device size", "Device size".into(), on, disabled, glyph)
}

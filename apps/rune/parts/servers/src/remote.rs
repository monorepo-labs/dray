//! Remote access on a row: its chips, the ways in, what Tailscale still wants,
//! and the code that pairs a device.

use rune::{Align, Color, El, Key, KeyEvent, PointerEvent, Shape, Side, Tx, canvas, col, el, row, text};
use ui_base::icons::dray;
use ui_base::kit::{Button, Dialog, Look, SHADOW_MD, Size, Variant, popover_surface, shadows, spinner};
use ui_base::{App, Place, Tailscale, fade, radius, type_};

use ui_base::servers::orgs::{mask_address, same_host};

use crate::model::Remote;
use crate::rows::{self, auto_focus, copy_icon, glyph_button, line, toggle_chip, word_button, wrong};
use crate::state::{
    self, PageState, Way, close_qr, copy, copy_token, flip_sharing, open_qr, page, page_mut, pick, pick_cancel,
    press_remote, qr_copy, qr_menu, turn_off, turn_off_key, turn_on,
};

/// `on_press` with the server's id.
fn on(id: &str, f: impl Fn(&mut App, &str, &mut Tx) + 'static) -> impl Fn(&mut App, &mut Tx) + 'static {
    let id = id.to_string();
    move |app, tx| f(app, &id, tx)
}

/// Remote, Share servers once Remote is on, and the QR that connects a device.
/// `here` is what the row calls its server; `reached_at` the address this app
/// connects to it by, where that is not SSH.
pub fn controls(app: &App, id: &str, here: &str, reached_at: Option<&str>) -> Vec<El> {
    let Some((page, remote)) = page(app).and_then(|p| Some((p, p.remotes.get(id)?))) else {
        return Vec::new();
    };
    let look = app.look();
    let row = page.rows.get(id);
    if row.is_some_and(|r| r.turning_off) {
        // Reached through its own relay, turning Remote off withdraws the only
        // route in, and the saved setting keeps it off across restarts.
        let address = remote.address.as_deref().filter(|_| remote.on);
        let cuts_off = reached_at.zip(address).is_some_and(|(a, b)| same_host(a, b));
        return vec![turn_off_in_place(look, id, cuts_off)];
    }
    if row.is_some_and(|r| r.picking) {
        return ways(app, id, remote);
    }
    let mut out = Vec::new();
    if let Some(sharing) = page.sharing.get(id).filter(|_| remote.on) {
        let tip = format!("Reach other servers in this organization through {here}");
        let key = format!("servers/{id}/share");
        let chip = toggle_chip(look, key, sharing.on, &dray::SHARE, "Share servers", Some(tip));
        out.push(chip.on_press(on(id, |app, id, _| flip_sharing(app, id))));
    }
    let way = remote.way();
    let glyph = match way {
        Way::Tailscale if remote.on => &dray::TAILNET,
        _ => &dray::REMOTE,
    };
    let tip = remote.on.then(|| way.label().to_string());
    let chip = toggle_chip(look, format!("servers/{id}/remote"), remote.on, glyph, "Remote", tip);
    out.push(chip.on_press(on(id, press_remote)));
    if let Some(address) = remote.address.as_deref().filter(|_| remote.on) {
        out.push(qr_button(app, id));
        qr_popover(app, page, id, address);
    }
    if let Some(to) = row.and_then(|r| r.switching) {
        switch_dialog(app, id, to, way);
    }
    out
}

/// Remote's own spot asking before it goes off. Escape, Cancel or a press
/// anywhere else keeps it on.
fn turn_off_in_place(look: &Look, id: &str, cuts_off: bool) -> El {
    fn keep(app: &mut App, id: &str) {
        page_mut(app).row(id).turning_off = false;
    }
    let ask = rows::Confirm {
        server: id,
        key: turn_off_key(id),
        verb: "Turn off Remote",
        lead: cuts_off.then_some("Disconnects Dray"),
        busy: false,
        quiet: false,
        wrap: true,
        keep: |app, id, _| keep(app, id),
        go: turn_off,
    };
    let (outside, escape) = (id.to_string(), id.to_string());
    ask.build(look)
        .on_any_press(move |app: &mut App, _, p: PointerEvent, _: &mut Tx| {
            if is_outside(&p) {
                keep(app, &outside);
            }
        })
        .on_escape(move |app: &mut App, _: &mut Tx| keep(app, &escape))
}

fn is_outside(p: &PointerEvent) -> bool {
    p.x < 0.0 || p.y < 0.0 || p.x > p.w || p.y > p.h
}

/// Each way in is its own choice, and picking one is what turns Remote on.
fn ways(app: &App, id: &str, remote: &Remote) -> Vec<El> {
    let look = app.look();
    let cancel = Button::new(pick_cancel(id)).label("Cancel").variant(Variant::Ghost);
    let cancel = auto_focus(word_button(look, cancel), pick_cancel(id))
        .on_press(on(id, |app, id, _| page_mut(app).row(id).picking = false));
    let relay = Button::new(format!("servers/{id}/pick-relay"))
        .label(Way::Relay.label())
        .icon(&dray::REMOTE)
        .variant(Variant::Outline);
    let relay = glyph_button(look, relay).on_press(on(id, |app, id, tx| pick(app, id, Way::Relay, tx)));
    // A server too old for Tailscale drops it from a switch, so picking it
    // there would start the public relay instead.
    let tailscale = remote
        .tailscale
        .and_then(|_| app.draw(Place::Tailscale(Tailscale::Choice(id))));
    std::iter::once(cancel).chain(tailscale).chain([relay]).collect()
}

/// Asks before Remote comes on over the other way, whose address no device
/// paired over the last one knows.
fn switch_dialog(app: &App, id: &str, to: Way, from: Way) {
    let look = app.look();
    let sm = |b: Button| word_button(look, b.font(type_::medium(type_::UI)));
    let close = {
        let id = id.to_string();
        move |app: &mut App, _: &mut Tx| page_mut(app).row(&id).switching = None
    };
    let key = format!("servers/{id}/switch");
    let cancel = Button::new(format!("{key}/cancel"))
        .label("Cancel")
        .variant(Variant::Outline);
    let go = Button::new(format!("{key}/go")).label("Switch");
    let dialog = Dialog::alert(key, format!("Switch to {}?", to.label()))
        .description(format!(
            "Devices connected over {} need the new QR or address.",
            from.label()
        ))
        .footer([
            sm(cancel).autofocus().on_press(close.clone()),
            sm(go).on_press(on(id, move |app, id, tx| turn_on(app, id, to, tx))),
        ]);
    app.float(|layer| dialog.build(look, layer, close));
}

/// What Remote access is doing, while it is worth a line: starting, or why it
/// is not answering or could not be switched.
pub fn status_line(look: &Look, remote: &Remote) -> Option<El> {
    if let Some(error) = remote.error.as_ref().filter(|e| !e.is_empty()) {
        return Some(wrong(look, error));
    }
    if !remote.on {
        return None;
    }
    let tailscale = remote.way() == Way::Tailscale;
    if remote.address.is_some() || (tailscale && remote.need.is_some()) {
        return None;
    }
    let words = if tailscale {
        "Starting remote access"
    } else {
        "Starting remote access. The first time takes about 30 seconds."
    };
    Some(
        row()
            .max_w_full()
            .items_center()
            .gap(6.0)
            .child(spinner(12.0, look.c.muted_foreground).shrink_by(0.0))
            .child(line(look, words).shrink()),
    )
}

// ── the pairing code ─────────────────────────────────────────────────────────

fn qr_button(app: &App, id: &str) -> El {
    let menu = qr_menu(id);
    Button::new(menu.clone())
        .name("Connect a device")
        .icon(&dray::QR)
        .icon_size(14.0)
        .variant(Variant::Secondary)
        .size(Size::IconSm)
        .build(app.look())
        .expanded(app.menu(&menu).is_some())
        .help("Connect a device")
        .on_press(on(id, |app, id, tx| {
            if app.menu(&qr_menu(id)).is_some() {
                close_qr(app, id);
            } else {
                open_qr(app, id, tx);
            }
        }))
}

/// A phone's or another machine's way in: a QR of address, token and name, and
/// both halves to copy. Neither the code's token nor the address is ever drawn
/// in full.
fn qr_popover(app: &App, page: &PageState, id: &str, address: &str) {
    let menu = qr_menu(id);
    if app.menu(&menu).is_none() {
        return;
    }
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let qr = page.qr.as_ref().filter(|q| q.server == id);
    let code = match qr {
        Some(state::Qr { svg: Some(svg), .. }) => qr_shape(svg),
        Some(state::Qr { error: Some(error), .. }) => text(error.clone())
            .font(type_::XS)
            .color(Color::BLACK.alpha(0.6))
            .center()
            .wrap_anywhere(),
        _ => spinner(16.0, Color::BLACK.alpha(0.4)),
    };
    let strip = |words: El, what: &'static str, name: &str| {
        let key = qr_copy(id, what);
        let button = copy_icon(app, key.clone(), name, radius::MD);
        let button = if what == "token" {
            button.on_press(on(id, |app, id, _| copy_token(app, id)))
        } else {
            let address = address.to_string();
            auto_focus(button, key.clone())
                .on_press(move |app: &mut App, tx: &mut Tx| copy(app, tx, key.clone(), address.clone()))
        };
        row()
            .h(28.0)
            .items_center()
            .gap(8.0)
            .child(words.truncate().grow(1.0).shrink())
            .child(button)
    };
    let small = type_::XS;
    let token = "Token ••••••••••••";
    let surface = col()
        .key(format!("{menu}/surface"))
        .role("dialog")
        .label("Connect a device")
        .w(240.0)
        .padding(12.0)
        .gap(12.0)
        .radius(radius::LG)
        .child(text("Connect a device").font(type_::medium(type_::UI)).color(ink))
        // White under the code whatever the theme: a scanner reads dark on light.
        .child(
            row()
                .size(216.0, 216.0)
                .center()
                .padding(12.0)
                .radius(radius::LG)
                .fill(Color::WHITE)
                .child(code),
        )
        .child(
            col()
                .child(strip(
                    text(mask_address(address)).font(small.mono()).color(ink),
                    "address",
                    "Copy address",
                ))
                .child(strip(
                    text(token)
                        .font(small)
                        .color(c.muted_foreground)
                        .spans(vec![rune::Span::new("Token ".len(), token.len()).mono().color(ink)]),
                    "token",
                    "Copy token",
                )),
        );
    let (outside, escape, own) = (id.to_string(), id.to_string(), id.to_string());
    let trigger = menu.clone();
    let (first, last) = (qr_copy(id, "address"), qr_copy(id, "token"));
    // The ring sits outside the 240px, as a box-shadow does.
    let surface = shadows(popover_surface(look, surface), SHADOW_MD)
        .outline(1.0, 0.0, fade(c.foreground, 0.1))
        .transition(rune::Transition::opacity())
        .focus_return(&menu)
        .on_escape(move |app: &mut App, _: &mut Tx| close_qr(app, &escape))
        // Tab goes round inside, as Radix's does, and never out from under it.
        .on_key_preview(move |_: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let tab = key.key == Key::Tab;
            if tab {
                let on_first = tx.focused() == Some(first.as_str());
                tx.focus(if on_first { last.clone() } else { first.clone() }, true);
            }
            tab
        })
        // A press on the button itself is its own to answer, or it would shut
        // here and open again there.
        .on_any_press(move |app: &mut App, _, p: PointerEvent, tx: &mut Tx| {
            if is_outside(&p) && !tx.is_hovered(&trigger) {
                close_qr(app, &outside);
            }
        })
        // Another server's code may have opened over this one, and is its own to drop.
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            page_mut(app).qr.take_if(|qr| qr.server == own);
        })
        // Radix slides it along its button's edge, up to the window's own.
        .anchored_fit(menu, Side::Right, Align::Start, 8.0)
        .anchored_flip_align(false)
        .anchored_margin(0.0);
    app.float(|layer| layer.push(surface));
}

/// The server's own SVG: one path of whole modules on a white square.
fn qr_shape(svg: &str) -> El {
    let Some((size, path)) = read_qr(svg) else {
        return el();
    };
    let shape = Shape::new()
        .fill_svg_crisp(path, Color::BLACK)
        .view_box(size[0], size[1]);
    canvas(shape).size(192.0, 192.0).role("img").label("Pairing QR code")
}

/// The code's size and its modules' path.
fn read_qr(svg: &str) -> Option<([f32; 2], &str)> {
    let after = |text: &'static str, from: &str| from.find(text).map(|at| at + text.len());
    let boxed = &svg[after("viewBox=\"", svg)?..];
    let mut sides = boxed[..boxed.find('"')?].split_whitespace().skip(2);
    let mut side = || sides.next()?.parse().ok();
    let size = [side()?, side()?];
    let path = &svg[after("<path", svg)?..];
    let path = &path[after(" d=\"", path)?..];
    Some((size, &path[..path.find('"')?]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_servers_code_and_nothing_else() {
        let svg = r##"<?xml version="1.0" standalone="yes"?><svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="96" height="96" viewBox="0 0 96 96" shape-rendering="crispEdges"><rect x="0" y="0" width="96" height="96" fill="#fff"/><path fill="#000" d="M8 8h2v2H8V8"/></svg>"##;
        assert_eq!(read_qr(svg), Some(([96.0, 96.0], "M8 8h2v2H8V8")));
        assert_eq!(read_qr("<html>gone</html>"), None);
    }
}

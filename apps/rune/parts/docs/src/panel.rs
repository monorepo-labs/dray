use rune::{El, LoopSpec, ScrollSpec, Side, Tx, col, icon, memo, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant};
use ui_base::theme::ScrollBar;
use ui_base::{App, Shortcut, fade, keycaps, radius, type_};
use ui_docs::{Body, Doc, Mode};

/// What `El::help_keys` puts before each cap. It takes keys only after words, so
/// a tooltip of caps alone writes its own.
const KEYCAP: &str = "\u{1f}";

/// The doc whose close is waiting on "Close without saving?", and its session.
#[derive(Default)]
struct Confirming(Option<(String, String)>);

/// The chips, what the doc on screen has to settle, and the doc.
///
/// No empty state: the tab is only there while something is open.
pub fn draw(app: &App, session: &str) -> El {
    let panel = col().key("docs").w_full().h_full().min_h(0.0);
    if ui_docs::docs(app, session).is_empty() {
        return panel;
    }
    let current = ui_docs::active(app, session);
    panel
        .child(bar(app, session, current))
        .children(current.and_then(|doc| ui_docs::stale_strip(app, session, doc)))
        .child(
            // Keyed, or the strip coming and going makes this a new box, and the
            // caret, the scroll and the keyboard's place in it are lost.
            col()
                .key("docs/body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .children(current.map(|doc| body(app, session, doc))),
        )
}

fn bar(app: &App, session: &str, current: Option<&Doc>) -> El {
    let docs = ui_docs::docs(app, session);
    // A bot's pane has no strip above, so this row is its top and holds Refresh.
    let top = app
        .store
        .session(session)
        .is_some_and(|s| app.store.bot_at(&s.cwd).is_some());
    let chord = docs.len() > 1 && crate::steps(app, session);
    let chips = docs.iter().map(|doc| {
        let active = current.is_some_and(|c| c.path == doc.path);
        chip(app, session, doc, active, chord)
    });
    let row = row()
        .w_full()
        .gap(4.0)
        .items_center()
        .px(8.0)
        .pt(12.0)
        // The border's own pixel counts in CSS and not here.
        .pb(if top { 4.0 } else { 9.0 })
        .child(
            row()
                .key("docs/chips")
                .scroll_x()
                .grow(1.0)
                .min_w(0.0)
                // In a row of their own: Rune stretches a scroller's only child
                // across it, which is what a lone chip would be.
                .child(row().gap(4.0).items_center().children(chips)),
        )
        .children(current.and_then(|doc| ui_docs::save_button(app, session, doc)))
        .children(top.then(|| refresh(app, session, current)))
        .children(current.map(|doc| ui_docs::mode_toggle(app, session, doc)));
    if top {
        row
    } else {
        row.border_sides([0.0, 0.0, 1.0, 0.0], app.look().c.border)
    }
}

fn chip(app: &App, session: &str, doc: &Doc, active: bool, chord: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let (ink, over) = if active {
        let ink = look.var("--sidebar-accent-foreground");
        (ink, ink)
    } else {
        (c.muted_foreground, c.foreground)
    };
    let pick = (session.to_string(), doc.path.clone());
    let shut = pick.clone();
    let name = row()
        .key("pick")
        .role("button")
        .label(doc.name())
        .gap(6.0)
        .py(4.0)
        .items_center()
        .child(icon(&lucide::FILE, 14.0).color(ink).group_color(over))
        .child(
            text(doc.name())
                .font(type_::UI)
                .color(ink)
                .group_color(over)
                .max_w(160.0)
                .truncate(),
        )
        .on_press(move |app: &mut App, _: &mut Tx| ui_docs::select_doc(app, &pick.0, &pick.1));
    let saving = doc.saving();
    // `strokeWidth={1.5}`, off the glyph's own 2.
    let glyph = |ink| icon(&lucide::X, 12.0).icon_stroke_scale(0.75).color(ink);
    let faint = if saving { 0.3 } else { 0.6 };
    // The cross takes the chip's hover ink at 60%, then full strength under its
    // own hover. A glyph answers one hover group, so that is two of them.
    let rest = glyph(fade(ink, faint)).group_color(fade(over, faint));
    let cross = row()
        .key("close")
        .role("button")
        .label(format!("Close {}", doc.name()))
        .padding(2.0)
        .size(16.0, 16.0)
        .radius(radius::SM)
        .hover_group_pointer()
        .children((!saving).then(|| glyph(over).group_opacity(0.0, 1.0)))
        // A write already sent can't be called off, so "Discard edits" would be a lie.
        .disabled(saving)
        .on_press(move |app: &mut App, _: &mut Tx| close(app, &shut.0, &shut.1));
    let cross = row().key("cross").child(rest.absolute(2.0, 2.0)).child(cross);
    let mut chip = row()
        .key(format!("chip/{}", doc.path))
        .gap(4.0)
        .pl(6.0)
        .pr(4.0)
        .items_center()
        .radius(radius::MD)
        .hover_group_pointer()
        .child(name)
        .children(doc.dirty().then(|| {
            let dot = ui_docs::dot(app, doc, ink);
            if doc.stale() { dot } else { dot.group_fill(over) }
        }))
        .child(cross);
    if active {
        chip = chip.fill(look.var("--sidebar-accent"));
    }
    let caps = step_caps(app);
    if chord && !caps.is_empty() {
        // Keycaps with no words: the name is on the chip, and the chord is all
        // there is to say.
        let caps: String = caps.iter().flat_map(|cap| [KEYCAP, cap]).collect();
        chip = chip.help(caps).help_side(Side::Bottom);
    }
    chip
}

/// The two step chords as one row of caps, the keys sharing a cap where the modifiers match.
fn step_caps(app: &App) -> Vec<String> {
    let (mut prev, next) = (keycaps(app, Shortcut::SubtabPrev), keycaps(app, Shortcut::SubtabNext));
    match (prev.split_last(), next.split_last()) {
        (Some((a, mods)), Some((b, also))) if mods == also => {
            let both = format!("{a}\u{2009}{b}");
            prev.pop();
            prev.push(both);
        }
        _ => prev.extend(next),
    }
    prev
}

pub fn close(app: &mut App, session: &str, path: &str) {
    match ui_docs::find(app, session, path) {
        Some(doc) if doc.saving() => {}
        Some(doc) if doc.dirty() => {
            app.part_mut::<Confirming>().0 = Some((session.into(), path.into()));
        }
        _ => ui_docs::close_doc(app, session, path),
    }
}

/// The question a close is waiting on. Up until it is answered, whatever is drawn under it.
pub fn confirm(app: &App) {
    let asked = app.part::<Confirming>().and_then(|c| c.0.clone());
    let Some((session, path)) = asked.filter(|(session, path)| ui_docs::find(app, session, path).is_some()) else {
        return;
    };
    let of = path.clone();
    ui_docs::discard_confirm(
        app,
        &of,
        move |app, _| {
            app.part_mut::<Confirming>().0 = None;
            ui_docs::discard_doc(app, &session, &path);
        },
        |app, _| app.part_mut::<Confirming>().0 = None,
    );
}

/// `RefreshButton`: quieter than other chrome, at 60% of the muted ink.
fn refresh(app: &App, session: &str, current: Option<&Doc>) -> El {
    let look = app.look();
    let ink = look.c.muted_foreground;
    let glyph = icon(&lucide::REFRESH_CW, 12.0).color(fade(ink, 0.6)).group_color(ink);
    let reading = current.is_some_and(|doc| matches!(doc.body, Body::Loading));
    let session = session.to_string();
    Button::new("docs/refresh")
        .name("Refresh")
        .trailing(if reading {
            glyph.looping(LoopSpec::rotation(1.0))
        } else {
            glyph
        })
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .build(look)
        .help("Refresh")
        .help_keys(keycaps(app, Shortcut::PanelRefresh))
        .help_side(Side::Left)
        .on_press(move |app: &mut App, _: &mut Tx| ui_docs::refresh_active(app, &session))
}

fn body(app: &App, session: &str, doc: &Doc) -> El {
    let look = app.look();
    let note = |words: &str, ink| {
        let line = text(words.to_string()).font(type_::UI).color(ink).wrap();
        col().w_full().px(12.0).py(8.0).child(line)
    };
    let ready = match &doc.body {
        Body::Loading => return note("Reading the file…", look.c.muted_foreground),
        Body::Failed(why) => return note(why, look.c.destructive),
        Body::Ready(ready) => ready,
    };
    if doc.mode == Mode::Edit {
        let editor = ui_docs::editor(app, session, doc, (12.0, 8.0));
        return editor.map_or_else(rune::el, |e| e.scroll_bar_styled(look.scroll_bar()));
    }
    let key = format!("doc/read/{session}/{}", doc.path);
    let version = (look.version(), ready.edit.content_revision());
    let page = memo(key.clone(), version, || {
        ui_markdown::reply(look, key.clone(), ready.draft(), false)
    });
    // One box for every doc, as React's is, so the next opens as far down as the last.
    col()
        .key("docs/page")
        .scroll(ScrollSpec::default())
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(col().w_full().px(12.0).py(8.0).child(page))
        .scroll_bar_styled(look.scroll_bar())
}

/// Drops the question with the session it was about.
pub fn forget(app: &mut App, session: &str) {
    let confirming = app.part_mut::<Confirming>();
    if confirming.0.as_ref().is_some_and(|(of, _)| of == session) {
        confirming.0 = None;
    }
}

#[cfg(test)]
pub fn asking(app: &App) -> bool {
    app.part::<Confirming>().is_some_and(|c| c.0.is_some())
}

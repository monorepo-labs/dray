//! The composer drawn.

use rune::{Anim, Color, Cursor, Curve, Easing, El, Icon, Shadow, Spring, Tx, col, el, icon, row, text};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Tip, Variant, focus_ring, grow, kbd, shadows, veiled};
use ui_base::shell::COLUMN;
use ui_base::{
    Action, App, Landmark, Place, Shortcut, Start, Tray, fade, json, keycaps, over, radius, taggable, type_,
};
use ui_editor::{Editor, Field};

use crate::state::{self, Key};
use crate::{attach_line, context, fit, keys, send};

const ROWS: usize = 10;
const NEW_ROWS: usize = 20;

static WORDMARK: Icon = Icon::svg("dray-wordmark", include_str!("wordmark.svg"));

pub fn archived(app: &App, key: &Key) -> bool {
    let session = key.as_deref().and_then(|id| app.store.session(id));
    session.is_some_and(|s| s.archived)
}

pub fn draw(app: &App, session: Option<&str>) -> El {
    // An open draft has a box of its own on the new-task page.
    let key = match session {
        Some(id) => Some(id.to_string()),
        None => app.part::<Start>().and_then(Start::composer_key),
    };
    if archived(app, &key) {
        return settled_bar(app, session.unwrap_or_default());
    }
    let new = session.is_none() && fit::welcoming(app).is_none();
    let menu = app.draw(Place::ComposerMenu(key.as_deref()));
    let listing = menu.is_some();

    let mut form = col()
        .key(format!("composer/{}", if new { "new" } else { "task" }))
        .w_full()
        .min_w(0.0)
        .max_w(COLUMN);
    if new {
        form = form.child(wordmark(app));
        // Where the new task's form lies, for what is drawn behind it.
        form = form
            .on_layout_tx(|app: &mut App, at, tx| {
                tx.live_only();
                app.act(Action::Lies(Landmark::Composer, Some(at)), tx);
            })
            .on_unmount(|app: &mut App, tx: &mut Tx| app.act(Action::Lies(Landmark::Composer, None), tx));
    }
    if new {
        // Over a chat's composer the window draws them, a bot's first one included.
        // A notice pads itself, as it does over a task's composer.
        let above = app.draw_all(Place::AboveComposer(None));
        form = form.children(above.into_iter().map(|e| col().mx(-16.0).child(e)));
    }
    form = form.children(error(app));
    if new {
        // So the + itself, not its button, lands on the text's edge.
        form = form.child(col().ml(-10.0).pb(6.0).child(toolbar(app, session)));
    } else if let Some(id) = session {
        form = form.children(app.draw(Place::Handoff(id)));
    }
    // The menu hangs off this, not off the card: a card with a blur of its own
    // would be all that the menu's blur could see.
    let anchor = col()
        .key("anchor")
        .w_full()
        .child(card(app, session, &key, new))
        .children(menu);
    form = form.child(anchor);
    if !new {
        form = form.child(col().w_full().pt(6.0).child(toolbar(app, session)));
    } else if !listing {
        form = form.child(hint(app, &key));
    }
    row()
        .key("composer")
        .w_full()
        .shrink_by(0.0)
        .justify_center()
        .px(16.0)
        // The new task's list is as far down as its page goes.
        .pb(if new && listing { 0.0 } else { 16.0 })
        .child(form)
}

fn wordmark(app: &App) -> El {
    let mark = icon(&WORDMARK, 120.0).color(fade(app.look().c.foreground, 0.1));
    el().key("wordmark")
        .size(120.0, 40.0)
        .mb(16.0)
        // Fitted to the width and centred on the box, as its mask is.
        .child(mark.absolute(0.0, -40.0))
        .children(app.draw(Place::OnWordmark))
        .a11y_hidden()
}

fn error(app: &App) -> Option<El> {
    let look = app.look();
    let error = app.store.error.clone()?;
    let close = row()
        .key("composer/dismiss-error")
        .role("button")
        .label("Dismiss error")
        .mt(1.0)
        .padding(2.0)
        .radius(radius::SM)
        .shrink_by(0.0)
        .cursor(Cursor::Pointer)
        .hover_group()
        .child(icon(&lucide::X, 14.0).color(look.c.destructive).group_opacity(0.7, 1.0))
        .on_press(|app: &mut App, _: &mut Tx| app.store.error = None);
    let words = text(error)
        .font(type_::UI)
        .color(look.c.destructive)
        .wrap()
        .selectable(true);
    let line = row()
        .key("composer/error")
        .w_full()
        .items_start()
        .gap(8.0)
        .px(4.0)
        .mb(8.0)
        .child(col().min_w(0.0).grow(1.0).child(words))
        .child(close);
    Some(line)
}

fn card(app: &App, session: Option<&str>, key: &Key, new: bool) -> El {
    let look = app.look();
    let mut card = col().key("card").w_full().radius(radius::XXL);
    if !new {
        let own = look.shadow("--shadow-composer");
        let mut shadow = if own.is_empty() {
            look.shadow("--shadow-surface")
        } else {
            own
        };
        let mut fill = look.c.composer;
        // A glow behind the chat would light up the box's see-through edge, so both it
        // and the fill lie on the bare page's colour there.
        if app.draw(Place::ChatBackdrop(session)).is_some() {
            let page = look.tab();
            fill = over(fill, page);
            // Rune paints the first of them lowest.
            shadow.splice(0..0, rims(&shadow, page));
        }
        card = veiled(shadows(card, shadow), fill)
            .border(1.0, look.var("--edge-surface"))
            .border_layout();
    }
    let tray = Tray {
        key: key.as_deref(),
        new_task: session.is_none(),
        server: &keys::server(app, key),
        takes_images: app.store.takes_images(),
    };
    let reply = session.and_then(|id| app.draw(Place::Replying(id)));
    card.children(app.draw_all(Place::ComposerGlow(session)))
        .children(reply.map(|strip| col().w_full().px(8.0).pt(8.0).child(strip)))
        .children(app.draw(Place::Attachments(tray)))
        .child(line(app, session, key, new))
        .children(app.draw(Place::DropToAttach))
}

/// The rings among `shadows`, in `under` alone, to lie beneath them.
fn rims(shadows: &[Shadow], under: Color) -> Vec<Shadow> {
    let ring = |s: &&Shadow| !s.inset && s.blur == 0.0 && (s.x, s.y) == (0.0, 0.0);
    shadows
        .iter()
        .filter(ring)
        .map(|s| Shadow { color: under, ..*s })
        .collect()
}

/// The text and the controls: beside each other, or the text's own whole line
/// with the controls under it.
fn line(app: &App, session: Option<&str>, key: &Key, new: bool) -> El {
    let stacked = fit::stacked(app);
    let mut words = col().key("words").min_w(0.0).child(field(app, key, new));
    let mut both = row()
        .key(fit::ROW)
        .w_full()
        .items_end()
        .justify_end()
        .gap(4.0)
        .on_layout_tx(|app: &mut App, [_, _, w, _], _| fit::measured(app, Some(w), None));
    if stacked {
        both = both.flex_wrap();
        words = words.w_full();
    } else {
        words = words.grow(1.0);
    }
    let mut controls = row()
        .key(fit::CONTROLS)
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .on_layout_tx(|app: &mut App, [_, _, w, _], _| fit::measured(app, None, Some(w)))
        .children(app.draw_all(Place::ComposerSend(key.as_deref())));
    if !new && !app.dictating() {
        controls = controls.child(send_button(app, session, key));
    }
    let pad = if new { 0.0 } else { 12.0 };
    col().w_full().px(pad).py(12.0).child(both.child(words).child(controls))
}

fn field(app: &App, key: &Key, new: bool) -> El {
    let look = app.look();
    let shown = state::of(app).and_then(|s| s.shown.as_ref()).filter(|s| s.key == *key);
    let plain;
    let editor = match shown {
        Some(shown) => &shown.editor,
        None => {
            plain = Editor::with(state::plain(app, key), state::text(app, key));
            &plain
        }
    };
    let own = key.clone();
    let mut field = Field::new(state::field(key), editor, move |app: &mut App| state::editor(app, &own))
        .font(type_::PROMPT)
        .rows(if new { NEW_ROWS } else { ROWS })
        .padding(if new { 0.0 } else { 4.0 }, 4.0)
        .on_change(state::typed)
        .on_caret(state::tell)
        .on_key(keys::typed);
    // A grid's target line wins: it says where a send lands.
    let target = ui_splits::groups::composer_target(app).filter(|_| !new);
    field = match keys::ghost(app, key) {
        Some(ghost) => field.placeholder(ghost).placeholder_key(Some(kbd(look, "Tab"))),
        None => field.placeholder(target.unwrap_or_else(|| placeholder(app, key, new))),
    };
    let (files, asks) = (key.clone(), key.clone());
    field
        .on_files(move |app: &mut App, content, tx| {
            ui_attachments::paste(app, files.as_deref(), content, tx, {
                let asks = asks.clone();
                move |app, words, tx| state::pasted(app, &asks, words, tx)
            })
        })
        .build(look)
}

/// What the box says while empty. The two that are always there lead, so the
/// line grows and shrinks at its end. `&` and `#` are named only where they
/// would do something.
fn placeholder(app: &App, key: &Key, new: bool) -> String {
    let session = key.as_deref().and_then(|id| app.store.session(id));
    let cwd = state::aimed(app, key);
    let bot = match session {
        Some(s) => app.store.bot_at(&s.cwd).is_some(),
        None => app.nav.new_bot.is_some(),
    };
    let mut says = vec![
        if new { "Describe a task." } else { "Follow-up." },
        if bot { "@bots." } else { "@files." },
        "/skills.",
    ];
    let own = session.map(|s| s.session_id.as_str());
    if taggable(app, own, cwd.as_deref())
        .iter()
        .any(|s| Some(s.session_id.as_str()) != own)
    {
        says.push("&tasks.");
    }
    let trackers = ui_issues::data(app).trackers().connected();
    if trackers.has(ui_base::dray_core::issues::IssueTracker::Github) {
        says.push("#issues and PRs.");
    } else if trackers.on().next().is_some() {
        says.push("#issues.");
    }
    says.join(" ")
}

const SWAP: Anim = Anim::new(Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0)));

/// Send, which is Stop while a turn runs and there is nothing to send. Both
/// glyphs are always there, so one turns into the other.
fn send_button(app: &App, session: Option<&str>, key: &Key) -> El {
    let look = app.look();
    let c = &look.c;
    let ready = send::can_send(app, key);
    let busy = session.is_some_and(|id| app.store.status_of(id) == SessionStatus::InProgress);
    let stopping = busy && !ready;
    let held = app.send_held(session);
    let title = match held {
        _ if stopping => "Stop".to_string(),
        Some(why) => why,
        None if busy => "Send — queued onto this turn".into(),
        None => "Send".into(),
    };
    let off = !stopping && !ready;
    let (fill, ink) = match off {
        true => (c.muted, c.muted_foreground),
        false => (c.primary, look.var("--primary-foreground")),
    };
    let glyph = |shown: bool, turn: f32, e: El| {
        let turned = if shown { 0.0 } else { turn };
        e.animated_changes()
            .opacity(if shown { 1.0 } else { 0.0 })
            .opacity_motion(SWAP)
            .scale(if shown { 1.0 } else { 0.5 })
            .scale_motion(SWAP)
            .rotate(turned)
            .rotate_motion(SWAP)
    };
    let quarter = std::f32::consts::FRAC_PI_2;
    // The icon's own outline filled: 18 of 24, and half its stroke either side.
    let square = el().size(40.0 / 3.0, 40.0 / 3.0).radius(2.0).fill(ink);
    let glyphs = el()
        .size(16.0, 16.0)
        .child(
            glyph(!stopping, quarter, icon(&lucide::ARROW_UP, 16.0).color(ink))
                .key("send")
                .absolute(0.0, 0.0),
        )
        .child(
            glyph(stopping, -quarter, square)
                .key("stop")
                .absolute(4.0 / 3.0, 4.0 / 3.0),
        );
    let button = row()
        .key("composer/send")
        .role("button")
        .label(title.clone())
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .border(1.0, Color::TRANSPARENT)
        .fill(fill)
        .child(glyphs);
    let button = if off {
        button.disabled(true)
    } else {
        shadows(focus_ring(look, button), look.shadow("--shadow-button"))
            .focus_border(c.ring)
            .hover_fill(fade(c.primary, 0.9))
            .cursor(Cursor::Pointer)
            .press_offset(0.0, 1.0)
            .on_press(move |app: &mut App, tx: &mut Tx| match state::current(app).flatten() {
                Some(id) if stopping => app.chats(|store| store.interrupt(&id)),
                _ => drop(send::submit(app, tx)),
            })
    };
    // Its own box: a button that is off hears no pointer to open a tooltip.
    row()
        .key("send-help")
        .radius(14.0)
        .shrink_by(0.0)
        .child(button)
        .help(title)
        .help_above()
}

fn toolbar(app: &App, session: Option<&str>) -> El {
    let look = app.look();
    let bot = match session.and_then(|id| app.store.session(id)) {
        Some(s) => app.store.bot_at(&s.cwd).is_some(),
        None => app.nav.new_bot.is_some(),
    };
    let own = session.map(String::from);
    let attach = Button::new("composer/attach")
        .name("Attach files")
        .icon(&lucide::PLUS)
        .size(Size::IconSm)
        .variant(Variant::Ghost)
        .muted()
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let key = match &own {
                Some(id) => Some(id.clone()),
                None => state::current(app).flatten(),
            };
            ui_attachments::pick(key.as_deref(), tx);
        });
    let tip = Tip::new("Attach files").keys(ui_base::hint(app, &[Shortcut::Attach]));
    let attach = app.tip("composer/attach", attach, tip);
    let mut bar = row()
        .key("composer/toolbar")
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(2.0)
        .px(4.0)
        .child(attach.shrink_by(0.0))
        .children(app.draw(Place::ComposerModel(session)));
    if !bot {
        bar = bar
            .children(app.draw_all(Place::ComposerTools(session)))
            .children(app.draw(Place::ComposerStance(session)));
    }
    let end = match session {
        Some(id) if bot => app.draw(Place::TaskStatus(id)),
        Some(id) => app
            .store
            .chats
            .get(id)
            .and_then(|c| c.context())
            .map(|of| context::ring(app, of)),
        None => None,
    };
    bar.child(grow()).children(end.map(|e| e.shrink_by(0.0)))
}

/// Under the new task's box. Gone while a menu is open, where Return is the menu's.
fn hint(app: &App, key: &Key) -> El {
    let look = app.look();
    let ink = fade(look.c.muted_foreground, 0.6);
    let says = |words: String| text(words).font(type_::UI).color(ink);
    let held = app.send_held(None);
    let line = match held {
        Some(why) => row().shrink_by(0.0).child(says(why)),
        None => match attach_line::draw(app, key) {
            Some(line) => row().min_w(0.0).shrink().child(line),
            None => row()
                .shrink_by(0.0)
                .items_center()
                .gap(4.0)
                .child(says("Press".into()))
                .child(icon(&lucide::CORNER_DOWN_LEFT, 12.0).color(ink))
                .child(says("to send".into()))
                .children(draft_hint(app, ink)),
        },
    };
    row()
        .key("composer/hint")
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .pt(8.0)
        .child(line)
        .children(app.draw(Place::AgentUpdate))
}

fn draft_hint(app: &App, ink: Color) -> Option<El> {
    let start = app.part::<Start>();
    let dot = text("·").font(type_::UI).color(ink);
    let words = if start.is_some_and(|s| s.draft.is_some()) {
        let lit = start.is_some_and(|s| s.nudged);
        text("Changes auto-saved")
            .font(type_::UI)
            .color(if lit { app.look().c.foreground } else { ink })
            .motion(Spring::new(0.3, 0.0))
    } else {
        let caps = keycaps(app, Shortcut::ComposerDraft);
        if caps.is_empty() {
            return None;
        }
        // "⌘S" on a Mac, "Ctrl+S" elsewhere, where the word runs into the key.
        let chord = caps.join(if cfg!(target_os = "macos") { "" } else { "+" });
        text(format!("{chord} to save as draft")).font(type_::UI).color(ink)
    };
    Some(row().items_center().gap(4.0).child(dot).child(words))
}

/// What a settled task has in place of a composer. The foot is as tall as the
/// toolbar it lacks, so the transcript does not move.
fn settled_bar(app: &App, id: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let tree = app.store.session(id).is_some_and(|s| s.worktree_name.is_some());
    let (own, tree_of) = (id.to_string(), id.to_string());
    let delete = tree.then(|| {
        Button::new("composer/delete-worktree")
            .label("Delete worktree")
            .variant(Variant::Ghost)
            .size(Size::Sm)
            .build(look)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                let ask = Action::DeleteWorktree {
                    session: tree_of.clone(),
                    ask: true,
                    quiet: false,
                };
                app.act(ask, tx);
            })
    });
    let back = Button::new("composer/unsettle")
        .label("Unsettle")
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .build(look)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.send("set_session_flags", json!({ "sessionId": own, "archived": false }));
        });
    let words = text("Unsettle this task to send a follow-up.")
        .font(type_::PROMPT)
        .color(c.muted_foreground)
        .wrap();
    let bar = row()
        .w_full()
        .max_w(COLUMN)
        .items_center()
        .justify_between()
        .gap(12.0)
        .radius(radius::XXL)
        .border(1.0, look.var("--hairline"))
        .border_layout()
        .fill(c.card)
        .padding(12.0)
        .child(col().min_w(0.0).shrink().px(4.0).child(words))
        .child(
            row()
                .shrink_by(0.0)
                .items_center()
                .gap(4.0)
                .children(delete)
                .child(back),
        );
    row()
        .key("composer/settled")
        .w_full()
        .shrink_by(0.0)
        .justify_center()
        .px(16.0)
        .pb(50.0)
        .child(bar)
}

#[cfg(test)]
mod tests {
    use ui_base::theme::{Palette, Theme};

    use super::*;

    #[test]
    fn only_a_ring_gets_a_rim() {
        for dark in [true, false] {
            let shadow = Theme::new(Palette::Default, dark, false).shadow("--shadow-composer");
            let rims = rims(&shadow, Color::WHITE);
            assert_eq!(rims.len(), 1, "dark={dark}");
            assert_eq!((rims[0].spread, rims[0].color), (1.0, Color::WHITE));
        }
    }
}

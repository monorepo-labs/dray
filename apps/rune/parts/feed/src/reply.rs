//! The box a reply is written in: one that grows to a few lines, with the
//! microphone and Send in it. Words alone, with no menus and no pictures.

use std::rc::Rc;

use rune::{El, Key, KeyEvent, Tx, icon, row};
use ui_base::icons::lucide;
use ui_base::kit::{Tip, shadows};
use ui_base::{App, Page, Place, radius, type_};
use ui_editor::{Editor, Field};
use ui_text::highlight::{Kind, Segment};

use crate::items::{self, Item, find};
use crate::{State, acts, state};

/// How tall it grows before it scrolls, in lines and its padding.
const ROWS: usize = 6;

/// What dictation calls the box of post `key`, among the app's composers.
pub fn composer(key: &str) -> String {
    format!("feed/{key}")
}

/// The key of a post's reply box.
pub fn field_key(key: &str) -> String {
    format!("feed/reply/{key}")
}

fn box_key(key: &str) -> String {
    format!("feed/box/{key}")
}

/// The key of the button that opens and shuts it, for a post that keeps one.
pub fn button_key(key: &str) -> String {
    format!("feed/reply-to/{key}")
}

/// A box of plain words.
pub fn editor() -> Editor {
    Editor::new(Rc::new(|text| vec![Segment::new(Kind::Text, text)]))
}

/// Opens a post's reply box, or shuts it.
pub fn toggle(app: &mut App, key: &str, tx: &mut Tx) {
    let Some(item) = find(app, key) else { return };
    if item.mine.replying {
        return close(app, key);
    }
    (item.mine.replying, item.mine.focused) = (true, false);
    item.mine.editor.get_or_insert_with(editor).focus(&field_key(key), tx);
}

/// Shuts it, keeping what was written for when it opens again.
fn close(app: &mut App, key: &str) {
    if let Some(item) = find(app, key) {
        item.mine.replying = false;
        items::sweep(app);
    }
}

/// Notes which box has the caret, and shuts an empty one the reader has left.
/// The window losing focus is no leaving, nor is a press on the box's own buttons.
pub fn tidy(app: &mut App, tx: &mut Tx) -> bool {
    let away = !app.window.get().focused;
    let (kept, gone) = (away || app.dictating(), app.nav.page != Page::Feed);
    let (mut left, mut writing) = (Vec::new(), None);
    for item in &mut app.part_mut::<State>().items {
        let mine = &mut item.mine;
        let Some(editor) = mine.editor.as_ref().filter(|_| mine.replying) else {
            continue;
        };
        if editor.focused() {
            mine.focused = true;
        }
        let key = &item.post.key;
        // One just opened is about to get it.
        if editor.focused() || !mine.focused {
            writing = Some(key.clone());
        }
        let near = || tx.is_hovered(&box_key(key)) || tx.is_hovered(&button_key(key));
        let blurred = mine.focused && !editor.focused() && !kept && !near();
        if editor.value().trim().is_empty() && (gone || blurred) {
            left.push(key.clone());
        }
    }
    left.iter().for_each(|key| close(app, key));
    let state = app.part_mut::<State>();
    let moved = !kept && state.writing != writing;
    if moved {
        // What waited above the box the caret was in may go.
        state.writing = writing;
        let nothing_held = state.writing.is_none() && state.hovered.is_none();
        items::sweep(app);
        if nothing_held {
            items::let_go(app, tx);
        }
    }
    moved || !left.is_empty()
}

/// The post whose box `composer` names.
fn named<'a>(app: &'a mut App, composer: Option<&str>) -> Option<&'a mut Item> {
    find(app, composer?.strip_prefix("feed/")?)
}

/// Adds dictated or handed-over words to a post's box. False where it has none.
pub fn append(app: &mut App, composer: Option<&str>, words: &str, tx: &mut Tx) -> bool {
    let Some(item) = named(app, composer) else {
        return false;
    };
    let field = field_key(&item.post.key);
    let editor = item.mine.editor.get_or_insert_with(editor);
    let there = editor.value().trim_end();
    editor.write(match there.is_empty() {
        true => words.trim().to_string(),
        false => format!("{there} {}", words.trim()),
    });
    item.mine.replying = true;
    editor.reveal(&field, tx);
    true
}

/// Puts `new` in place of `old` in a post's box, or adds it where `old` is gone.
pub fn replace(app: &mut App, composer: Option<&str>, old: &str, new: &str, tx: &mut Tx) -> bool {
    let editor = named(app, composer).and_then(|i| i.mine.editor.as_mut());
    let Some(editor) = editor else { return false };
    let there = editor.value();
    let Some(at) = there.rfind(old).filter(|_| !old.is_empty()) else {
        return append(app, composer, new, tx);
    };
    let next = format!("{}{}{}", &there[..at], new.trim(), &there[at + old.len()..]);
    editor.write(next);
    true
}

/// Puts the caret back in the box that is open, if the Feed is up.
pub fn focus(app: &mut App, tx: &mut Tx) -> bool {
    if app.nav.page != Page::Feed {
        return false;
    }
    let key = items::typing(&state(app).items).map(|i| i.post.key.clone());
    let item = key.as_ref().and_then(|key| find(app, key));
    if let Some(editor) = item.and_then(|i| i.mine.editor.as_mut()) {
        editor.focus(&field_key(&key.unwrap_or_default()), tx);
    }
    true
}

/// Shows what dictation has to say under the post it was for.
pub fn complain(app: &mut App, why: Option<String>) -> bool {
    if app.nav.page != Page::Feed {
        return false;
    }
    let key = items::typing(&state(app).items).map(|i| i.post.key.clone());
    match key.and_then(|key| find(app, &key)) {
        Some(item) => {
            item.mine.error = why;
            true
        }
        None => false,
    }
}

fn typed(app: &mut App, key: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            if !app.tip_escaped(event, tx) {
                tx.blur();
                close(app, key);
            }
            true
        }
        Key::Enter if !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo) => {
            if event.mods.shift {
                if let Some(editor) = find(app, key).and_then(|i| i.mine.editor.as_mut()) {
                    editor.insert("\n");
                    editor.reveal(&field_key(key), tx);
                }
            } else if !app.dictating() {
                acts::say(app, key, tx);
            }
            true
        }
        _ => false,
    }
}

/// A post's reply box, while it is open.
pub fn draw(app: &App, item: &Item) -> Option<El> {
    let editor = item.mine.editor.as_ref().filter(|_| item.mine.replying)?;
    let look = app.look();
    let c = &look.c;
    let key = item.post.key.clone();
    let (own, keys, written) = (key.clone(), key.clone(), key.clone());
    let placeholder = match item.who.bot {
        Some(_) => format!("Reply to {}", item.who.name),
        None => "Reply to this task".into(),
    };
    let field = Field::new(field_key(&key), editor, move |app: &mut App| {
        find(app, &own)?.mine.editor.as_mut()
    })
    .font(type_::SM)
    .rows(ROWS)
    .padding(0.0, 8.0)
    .placeholder(placeholder)
    .on_key(move |app, event, tx| typed(app, &keys, event, tx))
    .on_change(move |app, _| {
        // Emptied, a post the reader has dealt with has its minute again.
        let emptied = find(app, &written).is_some_and(|i| i.done && !i.drafted());
        if emptied {
            items::start_minute(app, &written);
        }
    })
    .build(look);
    let ready = item.drafted();
    let (fill, ink) = match ready {
        true => (c.primary, c.primary_foreground),
        false => (c.muted, c.muted_foreground),
    };
    let sends = key.clone();
    let send = row()
        .key("send")
        .role("button")
        .label("Send")
        .size(28.0, 28.0)
        .shrink_by(0.0)
        .center()
        .radius(radius::SM)
        .fill(fill)
        .child(icon(&lucide::ARROW_UP, 16.0).color(ink))
        .on_press(move |app: &mut App, tx: &mut Tx| acts::say(app, &sends, tx))
        .disabled(!ready);
    let send = (!app.dictating()).then(|| app.tip(&format!("feed/send/{key}"), send, Tip::new("Send")));
    let mic = app.draw_all(Place::ComposerSend(Some(&composer(&key))));
    let controls = row()
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .py(4.0)
        .children(mic)
        .children(send);
    let lift = look.shadow("--shadow-composer");
    let lift = if lift.is_empty() {
        look.shadow("--shadow-surface")
    } else {
        lift
    };
    Some(
        shadows(row(), lift)
            .key(box_key(&key))
            .grow(1.0)
            .min_w(0.0)
            .min_h(36.0)
            .items_end()
            .gap(4.0)
            .pl(15.0)
            .pr(4.0)
            .radius(radius::LG)
            .border(1.0, c.edge_surface)
            .fill(c.composer)
            .child(row().grow(1.0).min_w(0.0).child(field))
            .child(controls),
    )
}

//! The column beside the viewer: the filter, what it finds, and the edge that
//! is dragged (`FilesView.tsx`).

use std::time::Duration;

use rune::{Cursor, Drag, El, Icon, Key, KeyEvent, Phase, ScrollSpec, Side, Tx, col, el, icon, row, text, text_input};
use serde::Deserialize;
use ui_base::icons::{file_icon, lucide};
use ui_base::kit::focus_ring;
use ui_base::{App, Place, error_text, fade, json, radius, type_};

use crate::resize::{self, Pull};
use crate::tree::{self, note_line};
use crate::{State, open_relative, view, view_mut};

const SIDE: &str = "ade.filesListSide";
const SHOWN: &str = "ade.filesListShown";
const WIDTH: &str = "ade.filesListWidth";

/// How many matches to ask for: as far as someone scrolls before typing more.
const LIMIT: u32 = 25;
/// Skips the middle of a burst of typing.
const DEBOUNCE: Duration = Duration::from_millis(60);
/// The line between the list and the viewer.
const LINE: f32 = 1.0;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Match {
    pub path: String,
    pub name: String,
    /// Empty at the root.
    #[serde(default)]
    pub dir: String,
}

/// Right unless the reader moved it: the sidebar already holds the left edge.
pub fn on_left(app: &App) -> bool {
    app.prefs.str(SIDE) == Some("left")
}

pub fn shown(app: &App) -> bool {
    app.prefs.bool(SHOWN).unwrap_or(true)
}

/// Puts the caret in the box, which is what a reader comes here for most.
pub fn focus(app: &App, key: &str, tx: &mut Tx) {
    if shown(app) {
        tx.focus_when_shown(field_key(key), false);
    }
}

fn field_key(key: &str) -> String {
    format!("filter:{key}")
}

/// Starts the index the search reads, so the first letter does not wait on it.
pub fn warm(app: &mut App, key: &str) {
    let Some(cwd) = view(app, key).map(|v| v.cwd.clone()) else {
        return;
    };
    app.call("warm_file_index", json!({ "cwd": cwd }), |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("warm_file_index: {}", error_text(&e));
        }
    });
}

/// Fills the box as if it were typed.
pub fn type_in(app: &mut App, key: &str, query: &str) {
    if let Some(view) = view_mut(app, key) {
        view.query.replace_text(query);
    }
    typed(app, key);
}

/// The box's text moved.
fn typed(app: &mut App, key: &str) {
    let Some(view) = view_mut(app, key) else { return };
    view.hit = 0;
    view.asked += 1;
    let asked = view.asked;
    if view.query.text.trim().is_empty() {
        view.matches.clear();
        view.landed = false;
        return;
    }
    // Nothing on screen to protect yet, so the first one does not wait.
    let wait = view.landed;
    match app.handle().filter(|_| wait) {
        Some(handle) => {
            let key = key.to_string();
            std::thread::spawn(move || {
                std::thread::sleep(DEBOUNCE);
                handle.update(move |app, _| search(app, &key, asked));
            });
        }
        None => search(app, key, asked),
    }
}

fn search(app: &mut App, key: &str, asked: u64) {
    let Some(view) = view(app, key).filter(|v| v.asked == asked) else {
        return;
    };
    let args = json!({ "cwd": view.cwd, "query": view.query.text, "limit": LIMIT });
    let key = key.to_string();
    app.call("search_files", args, move |app, reply, _| {
        // One typed past, or a box cleared since, says nothing any more.
        let Some(view) = view_mut(app, &key).filter(|v| v.asked == asked) else {
            return;
        };
        match reply.map(serde_json::from_value) {
            Ok(Ok(matches)) => (view.matches, view.landed) = (matches, true),
            Ok(Err(e)) => log::warn!("search_files: {e}"),
            Err(e) => log::warn!("search_files: {}", error_text(&e)),
        }
    });
}

fn clear(app: &mut App, key: &str) {
    type_in(app, key, "");
}

fn pick(app: &mut App, key: &str, i: usize, tx: &mut Tx) {
    let Some(path) = view(app, key).and_then(|v| Some(v.matches.get(i)?.path.clone())) else {
        return;
    };
    open_relative(app, key, &path, tx);
    clear(app, key);
}

fn pressed(app: &mut App, key: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        clear(app, key);
        tx.focus_when_shown(tree::tree_key(key), true);
        return true;
    }
    let Some(view) = view_mut(app, key).filter(|v| !v.matches.is_empty()) else {
        return false;
    };
    match event.key {
        Key::Down => view.hit = (view.hit + 1).min(view.matches.len() - 1),
        Key::Up => view.hit = view.hit.saturating_sub(1),
        Key::Enter => {
            let hit = view.hit;
            pick(app, key, hit, tx);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
pub fn press(app: &mut App, key: &str, pressed_key: Key, tx: &mut Tx) -> bool {
    pressed(
        app,
        key,
        &KeyEvent {
            key: pressed_key,
            mods: Default::default(),
        },
        tx,
    )
}

/// The list, or the strip that brings it back.
pub fn list(app: &App, key: &str) -> El {
    let look = app.look();
    let left = on_left(app);
    let line = || el().w(LINE).h_full().fill(look.c.border);
    let column = |body: El| {
        let body = if left { [body, line()] } else { [line(), body] };
        row().key("list").h_full().items_stretch().children(body)
    };
    let head = row()
        .h(36.0)
        .w_full()
        .items_center()
        .px(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], look.c.border);
    if !shown(app) {
        return column(col().h_full().child(head.child(show_hide(app, key, left, false))));
    }
    let query = view(app, key).map(|v| v.query.clone()).unwrap_or_default();
    let filtering = !query.text.trim().is_empty();
    let (on_key, on_type, on_edit) = (key.to_string(), key.to_string(), key.to_string());
    let field = text_input(&query, type_::UI)
        .key(field_key(key))
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(look.c.foreground)
        .placeholder("Search files", look.c.muted_foreground)
        .label("Search files")
        .no_focus_ring()
        .on_edit(move |app: &mut App| {
            let views = &mut app.part_mut::<State>().views;
            &mut views.entry(on_edit.clone()).or_default().query
        })
        .on_input_change(move |app: &mut App, _: &mut Tx| typed(app, &on_type))
        .on_key_preview(move |app: &mut App, event, tx| pressed(app, &on_key, event, tx));
    let (other, glyph) = if left {
        ("right", &lucide::PANEL_RIGHT)
    } else {
        ("left", &lucide::PANEL_LEFT)
    };
    let search = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(
            icon(&lucide::SEARCH, 14.0)
                .icon_stroke_scale(0.75)
                .color(look.c.muted_foreground),
        )
        .child(field);
    let head = head
        .gap(4.0)
        .child(search)
        .child(
            tool(app, "list-side", format!("Move list to the {other}"), glyph)
                .on_press(move |app: &mut App| app.prefs.set(SIDE, other)),
        )
        .child(show_hide(app, key, left, true));
    let mut body = col()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .children(app.draw(Place::PickHead(key)))
        .child(head);
    if filtering {
        body = body.child(found(app, key));
    }
    if let Some(view) = view(app, key) {
        body = body.child(tree::tree(app, key, view, filtering));
    }
    column(body).w(width(app, key))
}

/// What the filter found, best first.
fn found(app: &App, key: &str) -> El {
    let look = app.look();
    let found_key = format!("found:{key}");
    let list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(4.0)
        .scroll(ScrollSpec::default());
    let Some(view) = view(app, key).filter(|v| !v.matches.is_empty()) else {
        return look.scroll_box(found_key, list.child(note_line(app, "No files match.")));
    };
    let rows = view.matches.iter().enumerate().map(|(i, found)| {
        let (hover, press) = (key.to_string(), key.to_string());
        let accent = look.var("--sidebar-accent");
        let name = text(found.name.clone())
            .font(type_::UI)
            .color(look.var("--sidebar-foreground"));
        let dir = (!found.dir.is_empty()).then(|| {
            text(found.dir.clone())
                .font(type_::UI)
                .color(look.c.muted_foreground)
                .truncate()
                .min_w(0.0)
        });
        let e = row()
            .key(format!("found-{i}"))
            .role("button")
            .label(found.name.clone())
            .w_full()
            .items_center()
            .gap(8.0)
            .px(8.0)
            .py(4.0)
            .help(found.path.clone())
            .help_delay(tree::NATIVE_TITLE)
            .child(file_icon(&found.path, false, 16.0))
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .items_center()
                    .child(name)
                    .children(dir),
            );
        let e = if i == view.hit {
            e.fill(accent)
        } else {
            e.hover_fill(fade(accent, 0.5))
        };
        e.on_hover(move |app: &mut App| {
            if let Some(view) = view_mut(app, &hover) {
                view.hit = i;
            }
        })
        .on_press(move |app: &mut App, tx: &mut Tx| pick(app, &press, i, tx))
    });
    look.scroll_box(found_key, list.children(rows))
}

/// A bare 14px glyph that lights under the pointer.
fn tool(app: &App, key: &str, name: String, glyph: &'static Icon) -> El {
    let look = app.look();
    let button = row()
        .key(key)
        .role("button")
        .label(name.clone())
        .padding(4.0)
        .radius(radius::MD)
        .hover_group()
        .help(name)
        .help_side(Side::Bottom)
        .child(tree::thin(glyph, look.c.muted_foreground).group_color(look.c.foreground));
    focus_ring(look, button)
}

fn show_hide(app: &App, key: &str, left: bool, shown: bool) -> El {
    let (name, glyph) = match (shown, left) {
        (true, true) => ("Hide file list", &lucide::PANEL_LEFT_CLOSE),
        (true, false) => ("Hide file list", &lucide::PANEL_RIGHT_CLOSE),
        (false, true) => ("Show file list", &lucide::PANEL_LEFT_OPEN),
        (false, false) => ("Show file list", &lucide::PANEL_RIGHT_OPEN),
    };
    let key = key.to_string();
    tool(app, "list-shown", name.into(), glyph)
        .expanded(shown)
        .on_press(move |app: &mut App, tx: &mut Tx| show(app, &key, !shown, tx))
}

pub fn show(app: &mut App, key: &str, on: bool, tx: &mut Tx) {
    app.prefs.set(SHOWN, on);
    if on {
        tree::restart(app, key, tx);
    }
}

/// How wide the list draws now, mid-drag or at rest.
fn width(app: &App, key: &str) -> f32 {
    let room = resize::room(app);
    match view(app, key).and_then(|v| v.drag) {
        Some(drag @ resize::Drag { raw: Some(raw), .. }) => resize::snap(raw, room, drag.pull()),
        _ => resize::snap(resize::stored(app), room, Pull::Rest),
    }
}

/// The list's inner edge, 10px to take hold of. Drawn after both columns, so
/// neither covers its half.
pub fn handle(app: &App, key: &str) -> Option<El> {
    if !shown(app) {
        return None;
    }
    let look = app.look();
    let left = on_left(app);
    let now = width(app, key);
    let (min, max) = resize::room(app);
    let e = el()
        .key("list-edge")
        .role("separator")
        .label("Resize the file list")
        .range_value(now as f64, min as f64, max as f64)
        .w(10.0)
        .h_full()
        .cursor(Cursor::ResizeColumn)
        .focusable(true)
        .no_focus_ring()
        .focus_fill(look.c.ring);
    let e = if left {
        e.absolute(now - LINE - 5.0, 0.0)
    } else {
        e.absolute_frac(1.0, 0.0).offset(LINE - now - 5.0, 0.0)
    };
    let (drag, keys) = (key.to_string(), key.to_string());
    Some(
        e.on_drag(move |app: &mut App, event: &mut Drag, tx: &mut Tx| {
            tx.instant();
            dragged(app, &drag, event, if left { event.dx } else { -event.dx });
        })
        .on_key(move |app: &mut App, event, _| {
            let step = match event.key {
                Key::Right => resize::STEP,
                Key::Left => -resize::STEP,
                Key::Home => {
                    app.prefs.set(WIDTH, resize::home(app));
                    return true;
                }
                _ => return false,
            };
            let to = width(app, &keys) + if left { step } else { -step };
            let to = resize::snap(to, resize::room(app), Pull::Rest);
            app.prefs.set(WIDTH, to);
            true
        }),
    )
}

fn dragged(app: &mut App, key: &str, event: &Drag, moved: f32) {
    let room = resize::room(app);
    match event.phase {
        Phase::Down if event.clicks == 2 => app.prefs.set(WIDTH, resize::home(app)),
        Phase::Down => {
            let start = width(app, key);
            if let Some(view) = view_mut(app, key) {
                view.drag = Some(resize::Drag::new(start));
            }
        }
        Phase::Move => {
            if let Some(drag) = view_mut(app, key).and_then(|v| v.drag.as_mut()) {
                drag.to(drag.start + moved, room);
            }
        }
        Phase::Up => {
            let drag = view_mut(app, key).and_then(|v| v.drag.take());
            if let Some(width) = drag.and_then(|d| d.end(room)) {
                app.prefs.set(WIDTH, width);
            }
        }
    }
}

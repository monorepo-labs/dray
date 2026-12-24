//! Every picture and recording of a chat, ten at a time (`AttachmentsPanel.tsx`).

use std::collections::HashMap;

use rune::{Color, Cursor, El, LineCap, LoopSpec, Shadow, Shape, TextStyle, Tx, canvas, col, el, icon, row, text};
use serde_json::{Value, json};
use ui_base::icons::lucide;
use ui_base::store::time;
use ui_base::turns::media::{Media, SessionMedia};
use ui_base::{App, Place, Reply, Shown, error_text, fade, kit, type_};

use crate::State;
use crate::older::{Held, Loading, OlderBy, all_media, cursor, src};
use crate::thumbs::{self, Thumbs};

/// How many the list opens on, and how many each Load more adds.
const PAGE: usize = 10;
/// Lucide's `play`, which the badge fills in.
const PLAY: &str = "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z";
/// Turns a server from before `list_attachments` sends in its place.
const OLD_SERVER_TURNS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    You,
    Ai,
}

const FILTERS: [(Filter, &str); 3] = [(Filter::All, "All"), (Filter::You, "You"), (Filter::Ai, "AI")];

/// What the list remembers. The panel outlives a session switch, so what is a
/// chat's own is filed under its newest session.
#[derive(Default)]
pub struct Attachments {
    /// Newest log first; more than one only for a bot's chat. `None` where there
    /// is nothing to show and nothing older to read.
    pub logs: Option<Vec<Held>>,
    pub older: OlderBy,
    shown: HashMap<String, usize>,
    filter: Filter,
    loading: bool,
    failed: bool,
    /// The picture the viewer is on, by its source: a new one landing would shift
    /// every place in the list.
    pub open: Option<String>,
    pub thumbs: Thumbs,
    /// How often it was put away: a read from before belongs to no list now.
    run: u32,
}

/// One press of Load more: the chat it was for, and the list it was pressed on.
struct Reading {
    pages: Loading,
    chat: String,
    run: u32,
}

/// The list as it is drawn.
pub struct List<'a> {
    pub visible: Vec<&'a SessionMedia>,
    /// Of the filtered set, not the page of it on screen.
    total: usize,
    more: bool,
    /// The filter in force, where there are two sides to pick between.
    filter: Option<Filter>,
}

impl Attachments {
    fn shown(&self) -> usize {
        let first = self.logs.iter().flatten().next();
        first.and_then(|l| self.shown.get(&l.session)).copied().unwrap_or(PAGE)
    }

    pub fn list(&self) -> List<'_> {
        let logs = self.logs.as_deref().unwrap_or_default();
        let mut items = all_media(logs, &self.older);
        // Over pictures all from one side they would sort the set into itself and nothing.
        let both = items.iter().any(|m| m.by_you) && items.iter().any(|m| !m.by_you);
        let filter = if both { self.filter } else { Filter::All };
        items.retain(|m| !src(m).is_empty() && (filter == Filter::All || m.by_you == (filter == Filter::You)));
        let (total, shown) = (items.len(), self.shown());
        items.truncate(shown);
        let unread = logs.iter().any(|l| cursor(l, self.older.get(&l.session)).is_some());
        List {
            visible: items,
            total,
            more: total > shown || unread,
            filter: both.then_some(filter),
        }
    }

    fn chat(&self) -> Option<String> {
        self.logs.iter().flatten().next().map(|l| l.session.clone())
    }

    fn show_more(&mut self, chat: String) {
        *self.shown.entry(chat).or_insert(PAGE) += PAGE;
    }

    /// Leaving the task takes the list down, so it comes back as it first was.
    pub fn reset(&mut self) {
        *self = Self {
            logs: self.logs.take(),
            run: self.run + 1,
            ..Self::default()
        };
    }

    /// The viewer's set and where it is in it, while it is open on one still listed.
    pub fn viewer(&self) -> Option<(Vec<Shown>, usize)> {
        let open = self.open.as_deref()?;
        let list = self.list().visible;
        let at = list.iter().position(|m| src(m) == open)?;
        let shown = list.iter().map(|m| Shown {
            src: src(m).into(),
            name: name(m),
            video: matches!(m.media, Media::Video(_)),
        });
        Some((shown.collect(), at))
    }
}

/// Whether a file is a copy kept under an id: `<uuid>.png`, `<uuid>-2.png`.
fn archived(file: &str) -> bool {
    let Some((stem, ext)) = file.split_once('.') else {
        return false;
    };
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !word(ext) {
        return false;
    }
    let mut parts = stem.split('-');
    let uuid = [8, 4, 4, 4, 12].into_iter().all(|len| {
        parts
            .next()
            .is_some_and(|p| p.len() == len && p.chars().all(|c| c.is_ascii_hexdigit()))
    });
    let count = parts
        .next()
        .is_none_or(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    uuid && count && parts.next().is_none()
}

/// What a row calls it: its file without the extension the picture already says.
fn name(m: &SessionMedia) -> String {
    let (path, kind) = match &m.media {
        Media::Video(path) => (Some(path.as_str()), "Recording"),
        Media::Image(image) => (image.path.as_deref(), "Image"),
    };
    let base = |p: &str| p.trim_end_matches('/').rsplit('/').next().unwrap_or(p).to_string();
    let file = m.name.clone().or_else(|| path.map(base)).unwrap_or_default();
    if file.is_empty() || archived(&file) {
        return kind.into();
    }
    match file.rsplit_once('.') {
        // A leading dot is the name.
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => stem.into(),
        _ => file,
    }
}

const TABULAR: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};

/// The section of the More tab.
pub fn section(app: &App, state: &Attachments) -> El {
    let look = app.look();
    let muted = look.c.muted_foreground;
    let list = state.list();
    let count = (!list.more && list.total > 1).then_some(list.total);
    let title = row()
        .gap(6.0)
        .items_center()
        .child(text("Attachments").font(type_::UI).color(muted))
        .children(count.map(|n| text(n.to_string()).font(TABULAR).color(muted)));
    let heading = row().w_full().items_center().px(12.0).pt(16.0).pb(8.0).child(title);
    let heading = match list.filter {
        Some(on) => heading.child(kit::grow()).child(filters(app, on)),
        None => heading,
    };
    let mut rows = col().w_full().gap(2.0).px(8.0).pb(8.0);
    if list.visible.is_empty() {
        // With older history unread, "none" would be a claim Load more could disprove.
        let note = if list.more {
            "None in recent messages."
        } else {
            "None yet."
        };
        rows = rows.child(el().px(6.0).py(4.0).child(text(note).font(type_::UI).color(muted)));
    }
    let rows = rows
        .children(list.visible.iter().map(|m| media_row(app, state, m)))
        .children(list.more.then(|| load_more_row(app, state)));
    col().key("attachments").w_full().child(heading).child(rows)
}

fn filters(app: &App, on: Filter) -> El {
    let c = &app.look().c;
    let one = |(filter, label): (Filter, &'static str)| {
        let words = text(label).font(type_::UI);
        let words = if filter == on {
            words.color(c.foreground)
        } else {
            words.color(c.muted_foreground).group_color(c.foreground)
        };
        row()
            .key(label)
            .role("button")
            .label(label)
            .checked(filter == on)
            .hover_group()
            .cursor(Cursor::Default)
            .child(words)
            .on_press(move |app: &mut App| {
                let state = &mut app.part_mut::<State>().attachments;
                state.filter = filter;
                state.open = None;
            })
    };
    row()
        .key("filters")
        .role("group")
        .label("Show attachments from")
        .gap(10.0)
        .children(FILTERS.map(one))
}

/// 24px of picture held 4px from every edge, so the row's corner runs with its own.
fn shape(app: &App, key: impl rune::IntoMemoKey) -> El {
    kit::focus_ring(
        app.look(),
        row()
            .key(key)
            .role("button")
            .w_full()
            .items_center()
            .gap(8.0)
            .padding(4.0)
            .radius(8.0)
            .cursor(Cursor::Default),
    )
}

fn hairline(app: &App, e: El) -> El {
    e.box_shadow(Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 0.5,
        color: app.look().c.border,
        inset: false,
    })
}

fn media_row(app: &App, state: &Attachments, m: &SessionMedia) -> El {
    let look = app.look();
    let video = matches!(m.media, Media::Video(_));
    let (src, name) = (src(m).to_string(), name(m));
    let when = Some(time::relative(&m.at, app.now)).filter(|w| !w.is_empty());
    let by = m.by_you.then(|| "You".to_string());
    let note: Vec<_> = by.into_iter().chain(when).collect();
    let label = format!("{} {name}", if video { "Play" } else { "Open" });
    shape(app, format!("media/{src}"))
        .label(label)
        .hover_fill(fade(look.var("--sidebar-accent"), 0.5))
        .child(thumb(app, &state.thumbs, &src, video))
        .child(
            text(name)
                .font(type_::UI)
                .color(look.var("--sidebar-foreground"))
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(note.join(" · "))
                .font(TextStyle {
                    features: "'tnum' 1",
                    ..type_::XS
                })
                .color(look.c.muted_foreground),
        )
        .on_press(move |app: &mut App| app.part_mut::<State>().attachments.open = Some(src.clone()))
}

fn thumb(app: &App, thumbs: &Thumbs, src: &str, video: bool) -> El {
    let look = app.look();
    let (picture, pending) = thumbs.draw(src);
    let mut tile = hairline(app, el().size(thumbs::SIZE, thumbs::SIZE).radius(4.0)).children(picture);
    if video {
        // A stroke keeps its points where the drawing is scaled down.
        let play = Shape::new()
            .fill_svg(PLAY, Color::WHITE)
            .stroke_svg(PLAY, 2.0 * 8.0 / 24.0, LineCap::Round, Color::WHITE)
            .view_box(24.0, 24.0);
        let play = canvas(play).size(8.0, 8.0).offset(1.0, 0.0);
        let badge = row()
            .size(16.0, 16.0)
            .center()
            .radius(8.0)
            .fill(fade(Color::BLACK, 0.55))
            .backdrop_blur(8.0)
            .child(play);
        tile = tile.child(row().absolute(0.0, 0.0).w_full().h_full().center().child(badge));
    }
    if pending {
        tile = tile.fill(look.c.muted).looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0));
    }
    tile
}

fn load_more_row(app: &App, state: &Attachments) -> El {
    let look = app.look();
    let c = &look.c;
    let glyph = if state.loading {
        kit::spinner(14.0, c.muted_foreground)
    } else {
        icon(&lucide::PLUS, 14.0)
            .color(c.muted_foreground)
            .group_color(c.foreground)
    };
    let tile = row().size(thumbs::SIZE, thumbs::SIZE).center().radius(4.0).child(glyph);
    let tile = if look.dark { tile.fill(c.card) } else { tile };
    let words = if state.failed {
        "Couldn't load more. Try again"
    } else {
        "Load more"
    };
    let words_el = text(words)
        .font(type_::UI)
        .color(c.muted_foreground)
        .group_color(c.foreground);
    let e = shape(app, "load-more")
        .label(words)
        .hover_group()
        .child(hairline(app, tile))
        .child(words_el);
    if state.loading {
        return e.disabled(true);
    }
    e.hover_fill(fade(look.var("--sidebar-accent"), 0.5))
        .on_press(load_more)
}

pub fn load_more(app: &mut App, tx: &mut Tx) {
    let state = &mut app.part_mut::<State>().attachments;
    let Some(chat) = state.chat() else { return };
    let total = state.list().total;
    let wanted = state.shown() + PAGE;
    if total >= wanted {
        return state.show_more(chat);
    }
    let Some(logs) = state.logs.clone().filter(|_| !state.loading) else {
        return;
    };
    state.loading = true;
    state.failed = false;
    let reading = Reading {
        pages: Loading::new(logs, state.older.clone(), wanted - total),
        chat,
        run: state.run,
    };
    advance(reading, app, tx);
}

/// Reads the next page, or files what was found.
fn advance(mut reading: Reading, app: &mut App, _tx: &mut Tx) {
    let state = &mut app.part_mut::<State>().attachments;
    if reading.run != state.run {
        return;
    }
    let Some((session, before)) = reading.pages.next_page() else {
        state.older = reading.pages.done();
        state.loading = false;
        return state.show_more(reading.chat);
    };
    // The media lines alone. A server from before this sends whole turns instead.
    let args = json!({ "sessionId": session, "before": before, "limit": PAGE });
    app.call("list_attachments", args, move |app, reply, tx| match reply {
        Ok(page) => land(reading, Ok(page), app, tx),
        Err(_) => {
            let args = json!({ "sessionId": session, "before": before, "turns": OLD_SERVER_TURNS });
            app.call("get_session_page", args, move |app, reply, tx| {
                land(reading, reply, app, tx)
            });
        }
    });
}

fn land(mut reading: Reading, reply: Reply, app: &mut App, tx: &mut Tx) {
    let read = |page: Value| serde_json::from_value(page).map_err(|e| e.to_string());
    match reply.map_err(|e| error_text(&e)).and_then(read) {
        Ok(page) => {
            reading.pages.land(page);
            advance(reading, app, tx);
        }
        Err(e) => {
            log::warn!("could not load older attachments: {e}");
            let state = &mut app.part_mut::<State>().attachments;
            if reading.run == state.run {
                state.loading = false;
                state.failed = true;
            }
        }
    }
}

/// Puts Load more in a state only a server can, for the snapshots.
#[doc(hidden)]
pub fn stage_loading(app: &mut App, failed: bool) {
    let state = &mut app.part_mut::<State>().attachments;
    state.failed = failed;
    state.loading = !failed;
}

/// The viewer over the list, where it is open.
pub fn viewer(app: &App, state: &Attachments) -> Option<El> {
    let (set, at) = state.viewer()?;
    app.draw(Place::Viewer(&set, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(path: &str, name: Option<&str>) -> SessionMedia {
        SessionMedia {
            media: Media::Video(path.into()),
            by_you: false,
            at: String::new(),
            name: name.map(str::to_string),
        }
    }

    #[test]
    fn a_row_is_named_by_its_file_without_the_extension() {
        assert_eq!(name(&video("/r/flow.final.mp4", None)), "flow.final");
        assert_eq!(name(&video("/r/x.mp4", Some("Shot one.png"))), "Shot one");
        assert_eq!(name(&video("/r/.hidden", None)), ".hidden");
        assert_eq!(name(&video("/r/plain", None)), "plain");
    }

    #[test]
    fn a_copy_kept_by_id_is_named_for_what_it_is() {
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        for file in [format!("/a/{id}.mp4"), format!("/a/{id}-12.mp4"), String::new()] {
            assert_eq!(name(&video(&file, None)), "Recording", "{file}");
        }
        assert_eq!(name(&video(&format!("/a/{id}-x.mp4"), None)), format!("{id}-x"));
    }
}

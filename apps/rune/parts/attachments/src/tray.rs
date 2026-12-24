//! What is pinned to the composer, over the text it will be sent with
//! (`AttachmentTray.tsx`).
//!
//! An image goes to the model as pixels, so it is shown as pixels. Anything else
//! goes as a path, so it gets a path's own row: the type's glyph and the name.
//! Both are the same height, so a mixed tray still reads as one row.

use rune::{Cursor, El, SurfaceFit, Tx, col, el, icon, row, text};
use ui_attachments::{Pinned, Upload, keep_uploading, pinned, take_off, upload_of};
use ui_base::icons::lucide;
use ui_base::kit::focus_ring;
use ui_base::store::place::LOCAL;
use ui_base::{Action, App, Tray, fade, radius, type_};

use crate::{Composer, Shown};

const TILE: f32 = 56.0;
const EDGE: f32 = 1.0;

pub fn draw(app: &App, of: Tray) -> El {
    let tray = pinned(app, of.key);
    let here = watch(of);
    if tray.is_empty() {
        return here;
    }
    let look = app.look();
    let line = |words: String, color| text(words).w_full().wrap().font(type_::UI).color(color);
    let mut list = col().w_full().gap(8.0).pt(12.0).child(here);
    if !of.new_task {
        list = list.px(12.0);
    }
    let tiles = tray.iter().map(|p| tile(app, of, p));
    list = list.child(row().role("list").w_full().flex_wrap().gap(8.0).children(tiles));
    if of.server != LOCAL {
        // A red edge alone says something is wrong and not what.
        list = list.children(tray.iter().filter_map(|p| {
            let error = upload_of(app, of.server, &p.file.path)?.error?;
            let words = format!("{}: {error}", p.file.name);
            Some(line(words, look.c.destructive).key(format!("error/{}", p.file.path)))
        }));
    }
    // Said, not enforced. The image is still sent: the agent's own refusal names
    // what was wrong, and Dray's copy of what a model takes can be stale.
    if !of.takes_images && tray.iter().any(|p| p.file.preview.is_some()) {
        let words = "This model takes text only — the image will be sent, and the provider may refuse it.";
        list = list.child(line(words.into(), look.c.muted_foreground).key("text-only"));
    }
    list
}

/// Says which composer is on screen and where it sends, as it comes up and each
/// time that changes. It draws nothing and takes no room.
fn watch(of: Tray) -> El {
    let key = of.key.map(str::to_string);
    let (server, new_task) = (of.server.to_string(), of.new_task);
    let name = format!("attachments/{new_task}/{server}/{}", of.key.unwrap_or_default());
    el().key(name)
        .absolute(0.0, 0.0)
        .on_mount(move |app: &mut App, tx: &mut Tx| {
            app.part_mut::<Composer>().0 = Some(Shown {
                key: key.clone(),
                new_task,
            });
            keep_uploading(app, key.as_deref(), &server, new_task, tx);
        })
}

fn tile(app: &App, of: Tray, pin: &Pinned) -> El {
    let look = app.look();
    let c = &look.c;
    let file = &pin.file;
    let sending = (of.server != LOCAL).then(|| upload_of(app, of.server, &file.path).unwrap_or_default());
    let edge = match &sending {
        Some(Upload { error: Some(_), .. }) => c.destructive,
        _ => c.hairline_strong,
    };
    let frame = |e: El| {
        e.h(TILE)
            .radius(radius::LG)
            .border(EDGE, edge)
            .border_layout()
            .fill(c.card)
    };
    let id = &file.path;

    let face = if file.preview.is_some() {
        let inner = TILE - 2.0 * EDGE;
        let photo = pin.picture.as_ref().map(|p| {
            el().size(inner, inner)
                .radius(radius::LG - EDGE)
                .pixels_fit(p.pixels(), SurfaceFit::Fill)
        });
        let (key, path) = (of.key.map(str::to_string), id.clone());
        let button = frame(row().w(TILE).center())
            .key(format!("open/{id}"))
            .role("button")
            .label(format!("Open {}", file.name))
            .cursor(Cursor::ZoomIn)
            .children(photo)
            .on_press(move |app: &mut App, tx: &mut Tx| view(app, key.as_deref(), &path, tx));
        focus_ring(look, button)
    } else {
        frame(row())
            .max_w(224.0)
            .px(10.0)
            .items_center()
            .gap(8.0)
            .child(icon(&lucide::FILE, 20.0).color(c.muted_foreground).shrink_by(0.0))
            .child(
                text(file.name.clone())
                    .font(type_::UI)
                    .color(c.foreground)
                    .min_w(0.0)
                    .truncate(),
            )
    };

    // Over the tile rather than beside it, so a tray of several says which file
    // is still going with no second row of bars.
    let pending = sending.filter(|s| s.path.is_none() && s.error.is_none()).map(|s| {
        let total = if s.total > 0 { s.total } else { file.size.max(1) };
        row()
            .key("pending")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .radius(radius::LG)
            .fill(fade(c.background, 0.7))
            .inert()
            .child(
                text(format!("{}%", s.sent * 100 / total))
                    .font(type_::UI)
                    .font_features([(*b"tnum", 1)])
                    .color(c.foreground),
            )
    });

    // Drawn on hover alone, so a full tray isn't a row of crosses, but always
    // there for the keyboard.
    let cross = format!("remove/{id}");
    let (key, path) = (of.key.map(str::to_string), id.clone());
    let remove = row()
        .key(cross.clone())
        .role("button")
        .label(format!("Remove {}", file.name))
        .pin(None, Some(-6.0), Some(-6.0), None)
        .size(18.0, 18.0)
        .center()
        .radius(9.0)
        .border(1.0, c.border)
        .fill(c.secondary)
        .cursor(Cursor::Pointer)
        .no_focus_ring()
        .group_opacity(0.0, 1.0)
        .group_focus_within(cross)
        .child(
            icon(&lucide::X, 12.0)
                .icon_stroke_scale(1.25)
                .color(look.var("--secondary-foreground")),
        )
        .on_press(move |app: &mut App, tx: &mut Tx| take_off(app, key.as_deref(), &path, tx));

    // No tooltip: the path is what the reader already knows, having just picked it.
    el().key(format!("tile/{id}"))
        .role("listitem")
        .hover_group_pointer()
        .child(face)
        .children(pending)
        .child(remove)
}

/// Opens the viewer on `path`, over this tray's pictures alone.
fn view(app: &mut App, key: Option<&str>, path: &str, tx: &mut Tx) {
    let pictures = pinned(app, key).iter().filter(|p| p.file.preview.is_some());
    let paths: Vec<String> = pictures.map(|p| p.file.path.clone()).collect();
    if let Some(at) = paths.iter().position(|p| p == path) {
        app.act(Action::OpenPictures { paths, at }, tx);
    }
}

//! What is pinned to the composer, over the text it will be sent with
//! (`AttachmentTray.tsx`).
//!
//! An image goes to the model as pixels, so it is shown as pixels. Anything else
//! goes as a path, so it gets a path's own row: the type's glyph and the name.
//! Both are the same height, so a mixed tray still reads as one row.

use rune::{Cursor, Curve, Easing, El, SurfaceFit, TextStyle, Tx, col, el, icon, row, text};
use ui_attachments::{Attachment, Pinned, Upload, keep_uploading, pinned, stop_uploading, take_off, upload_of};
use ui_base::icons::{file_icon, lucide};
use ui_base::store::place::LOCAL;
use ui_base::{Action, App, Page, Picture, Tray, fade, radius, type_};

use crate::{Composer, Shown};

const TILE: f32 = 56.0;
const EDGE: f32 = 1.0;
/// The page's own type, which nothing sets on the tile's button.
const ALT: TextStyle = TextStyle {
    size: 16.0,
    ..type_::CHAT
};
/// Tailwind's own transition.
const FADE: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));

pub fn draw(app: &App, of: Tray) -> El {
    let tray = pinned(app, of.key);
    // One element whether or not it holds anything, so its leaving the screen
    // means the composer's.
    let list = col()
        .key(format!("attachments/{}", of.new_task))
        .w_full()
        .child(arrives(of))
        .on_unmount(leaves(of.new_task));
    if tray.is_empty() {
        return list.absolute(0.0, 0.0);
    }
    let look = app.look();
    let line = |words: String, color| text(words).w_full().wrap().font(type_::UI).color(color);
    let mut list = list.gap(8.0).pt(12.0);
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
fn arrives(of: Tray) -> El {
    let key = of.key.map(str::to_string);
    let (server, new_task) = (of.server.to_string(), of.new_task);
    let name = format!("{server}/{}", of.key.unwrap_or_default());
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

pub(crate) fn leaves(new_task: bool) -> impl Fn(&mut App, &mut Tx) {
    move |app, _| {
        if app.nav.page != Page::Settings {
            app.part_mut::<Composer>().0.take_if(|s| s.new_task == new_task);
            stop_uploading(app);
        }
    }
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
        let photo = match &pin.picture {
            Some(p) if p.error().is_none() => el().pixels_fit(p.pixels(), SurfaceFit::Fill),
            // One that is no picture has its name, as an `<img>` falls back to its `alt`.
            _ => col()
                .items_start()
                .child(icon(&lucide::IMAGE, 16.0).color(c.muted_foreground))
                .child(text(file.name.clone()).font(ALT).color(c.foreground).nowrap()),
        };
        let photo = photo
            .size(inner, inner)
            .radius(radius::LG - EDGE)
            .clip_rounded(radius::LG - EDGE);
        let (key, path) = (of.key.map(str::to_string), id.clone());
        let button = frame(row().w(TILE).center())
            .key(format!("open/{id}"))
            .role("button")
            .label(format!("Open {}", file.name))
            .cursor(Cursor::ZoomIn)
            .child(photo)
            .on_press(move |app: &mut App, tx: &mut Tx| view(app, key.as_deref(), &path, tx));
        // The browser's own outline, astride the button's square edge.
        button.focus_ring(2.0, -1.0, fade(c.ring, 0.5)).focus_ring_radius(2.0)
    } else {
        frame(row())
            .max_w(224.0)
            .px(10.0)
            .items_center()
            .gap(8.0)
            .child(file_icon(id, false, 20.0))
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
        .no_focus_ring()
        .group_opacity(0.0, 1.0)
        .group_motion(FADE, FADE)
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

/// Opens the viewer on `path`, over this tray's pictures alone. They are shown
/// as they were pinned, since the file may have changed or gone since.
fn view(app: &mut App, key: Option<&str>, path: &str, tx: &mut Tx) {
    let shown = pinned(app, key)
        .iter()
        .filter_map(|p| Some((&p.file, p.file.preview.as_deref()?)));
    let Some(at) = shown.clone().position(|(file, _)| file.path == path) else {
        return;
    };
    let picture = |(file, src): (&Attachment, &str)| Picture {
        src: src.into(),
        name: file.name.clone(),
    };
    let pictures = shown.map(picture).collect();
    app.act(Action::OpenPictures { pictures, at }, tx);
}

//! Dropping files on the window. The whole of it is the target, or a file aimed
//! at the composer under a long chat would have a 60px strip to hit. The card is
//! where the hint is drawn, since that is where the file is about to land.

use rune::{El, Tx, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::{App, fade, radius, type_};

use crate::composer;

/// Files are being dragged over the window.
#[derive(Default)]
struct Dragging(bool);

pub fn target(app: &App) -> Option<El> {
    let settled = |id: String| app.store.session(&id).is_some_and(|s| s.archived);
    if composer(app).is_some_and(settled) {
        return None;
    }
    let pane = el()
        .key("attachments/drop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .on_drop_hover(|app: &mut App, over, _| app.part_mut::<Dragging>().0 = over)
        .on_drop_files(|app: &mut App, files, tx: &mut Tx| {
            app.part_mut::<Dragging>().0 = false;
            let paths = files.iter().filter_map(|f| f.to_str().map(str::to_string));
            let to = composer(app);
            ui_attachments::add(app, to.as_deref(), paths.collect(), tx, |_, _, _| {});
        });
    Some(pane)
}

pub fn hint(app: &App) -> Option<El> {
    app.part::<Dragging>().filter(|d| d.0)?;
    let c = &app.look().c;
    let hint = row()
        .key("attachments/drop-hint")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .gap(8.0)
        .radius(radius::XXL)
        .border(2.0, fade(c.muted_foreground, 0.25))
        .fill(fade(c.background, 0.7))
        .child(icon(&lucide::PAPERCLIP, 14.0).color(c.muted_foreground))
        .child(text("Drop to attach").font(type_::UI).color(c.muted_foreground));
    Some(hint)
}

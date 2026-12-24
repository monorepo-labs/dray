//! The selected file's diff, filling the Diff view (`components/changes/DiffPane.tsx`).

use rune::{El, col, memo, row, text};
use ui_base::{App, type_};

use crate::bits::{COLUMNS, ROWS, back_to, centred, file_icon, icon_toggle, note, ruled, size};
use crate::changes::split_path;
use crate::data::{ChangeSet, ChangedFile, Unreadable, unreadable_text};
use crate::panel::{diff_view, drawn};
use crate::reads::{self, FileRead, FileWant, Spot};
use crate::{fx, held};

const STYLE: &str = "ade.diffStyle";

/// Two columns, unless the reader chose one.
fn split(app: &App) -> bool {
    app.prefs.str(STYLE) != Some("unified")
}

pub fn pane(app: &App, id: &str, cwd: &str, file: Option<(&ChangeSet, &ChangedFile)>, empty: &str) -> El {
    let look = app.look();
    let frame = || col().w_full().grow(1.0).min_h(0.0);
    let Some((set, file)) = file else {
        return frame().child(centred(look, empty, false, 24.0));
    };
    let split = split(app);
    let spot: Spot = (id.into(), None);
    let want = FileWant::new(cwd, set, file);
    let effect = {
        let (spot, want) = (spot.clone(), want.clone());
        fx("file", want.clone(), move |app, _| {
            reads::sync_file(app, spot.clone(), want.clone())
        })
    };
    let style = {
        let spot = spot.clone();
        fx("style", (id, split), move |app, _| {
            reads::set_split(app, spot.clone(), split)
        })
    };

    let muted = look.c.muted_foreground;
    let (dir, name) = split_path(&file.path);
    let path = row()
        .items_center()
        .gap(6.0)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .help(file.path.clone())
        .help_delay(0.5)
        .child(text(name).font(type_::UI).color(look.var("--sidebar-foreground")))
        .children((!dir.is_empty()).then(|| {
            text(dir.trim_end_matches('/'))
                .font(type_::UI)
                .color(muted)
                .truncate()
                .shrink()
                .min_w(0.0)
        }));
    let toggle = icon_toggle(
        look,
        "changes/style",
        &[(&COLUMNS, "Split view"), (&ROWS, "Unified view")],
        !split as usize,
        |i, e| {
            let style = ["split", "unified"][i];
            e.on_press(move |app: &mut App| app.prefs.set(STYLE, style))
        },
    );
    let head = row()
        .h(35.0)
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .child(file_icon(look, &file.path))
        .child(path)
        .child(size(look, file))
        .child(toggle);

    let body = if file.binary {
        note(look, unreadable_text(Unreadable::Binary), false)
    } else {
        let read = held(app).reads.files.get(&spot);
        drawn(app, read, "Loading…").unwrap_or_else(|| {
            let key = format!("changes/diff/{id}");
            let at = read.map(|r| r.scroll.clone()).unwrap_or_default();
            let version = (look.version(), id, read.map(FileRead::version));
            // Named for the screen, as two can be up and each calls its first
            // line the same.
            let code = memo(format!("changes/pane/{id}"), version, || {
                let at = at.clone();
                let view = diff_view(app, &spot, key.clone()).on_scroll_offset(move |to| at.set(to.offset[1]));
                let view = ui_code::diff::dressed(view, look).build(app, &ui_code::diff::kit(look));
                col().w_full().h_full().min_h(0.0).child(view)
            });
            // `--diffs-gap-block`, dialled down here so the code meets the header.
            // As tall as the code and no taller, so the page shows under a short one.
            let rows = rune::memo::layout(&format!("{key}/scroll/rows"));
            let body = back_to(col(), format!("{key}/scroll"), at.get())
                .key("changes/code")
                .w_full()
                .min_h(0.0)
                .py(6.0);
            match rows {
                Some([_, _, _, h]) if h > 0.0 => body.h(h + 12.0).shrink(),
                _ => body.h_full(),
            }
            .fill(ui_code::diff::background(look))
            .child(code)
        })
    };
    frame()
        .child(style)
        .child(effect)
        .child(ruled(look, head))
        .child(col().w_full().grow(1.0).min_h(0.0).child(body))
}

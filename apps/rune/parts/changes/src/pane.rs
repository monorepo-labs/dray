//! The selected file's diff, filling the Diff view (`components/changes/DiffPane.tsx`).

use rune::{El, Side, col, row, text};
use ui_base::icons::{file_icon, lucide};
use ui_base::kit::{Tip, icon_toggle};
use ui_base::{App, type_};

use crate::bits::{centred, note, ruled, scroller, size};
use crate::changes::split_path;
use crate::data::{ChangeSet, ChangedFile, Unreadable, unreadable_text};
use crate::panel::drawn;
use crate::reads::{self, FileWant, Spot};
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
        .child(
            text(name)
                .font(type_::UI)
                .color(look.var("--sidebar-foreground"))
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children((!dir.is_empty()).then(|| {
            text(dir.trim_end_matches('/'))
                .font(type_::UI)
                .color(muted)
                .truncate()
                // Gives way whole before the name does.
                .shrink_by(9999.0)
                .min_w(0.0)
        }));
    // Named for the screen: two can be up, and a tooltip goes by its key.
    let key = format!("changes/style/{id}");
    let options = [("Split view", &lucide::COLUMNS2), ("Unified view", &lucide::ROWS3)];
    let toggle = icon_toggle(look, &key, &options, !split as usize, |i, e| {
        let style = ["split", "unified"][i];
        let e = e.on_press(move |app: &mut App| app.prefs.set(STYLE, style));
        app.tip(&format!("{key}/{i}"), e, Tip::new(options[i].0).side(Side::Left))
    });
    let head = row()
        .h(35.0)
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .child(file_icon(&file.path, false, 16.0))
        .child(path)
        .child(size(look, file).shrink_by(0.0))
        .child(toggle.shrink_by(0.0));

    let body = if file.binary {
        note(look, unreadable_text(Unreadable::Binary), false)
    } else {
        let read = held(app).reads.files.get(&spot);
        let code = drawn(app, spot, read, format!("changes/pane/{id}"), Some(split));
        let at = read.filter(|r| r.loaded.is_some()).map(|r| &r.scroll);
        scroller(look, format!("changes/diff/{id}"), at, [code])
    };
    frame()
        .child(effect)
        .child(ruled(look, head))
        .child(col().w_full().grow(1.0).min_h(0.0).child(body))
}

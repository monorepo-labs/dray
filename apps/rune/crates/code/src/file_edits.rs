//! The edits of one patch (`components/chat/FileEdits.tsx`). Codex sends each
//! with a diff already made, so this colours its lines and compares nothing.

use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{Anim, Color, CubicBezier, Cursor, Curve, Easing, El, TextStyle, Tx, col, icon, row, text};
use ui_icons::lucide;
use ui_theme::{Theme, fade, radius, type_};

/// One file a patch touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdit {
    pub path: String,
    /// `add`, `update`, `delete`: with the path, what tells two edits apart.
    pub change: String,
    pub unified_diff: Option<String>,
}

impl FileEdit {
    /// Names the edit in [`EditsOpen`].
    pub fn key(&self) -> String {
        format!("{}-{}", self.path, self.change)
    }
}

/// Which of a patch's edits the reader has open. None are to begin with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditsOpen(BTreeSet<String>);

impl EditsOpen {
    /// Opens the edit [`FileEdit::key`] names, or shuts it.
    pub fn toggle(&mut self, key: &str) {
        if !self.0.remove(key) {
            self.0.insert(key.into());
        }
    }
}

/// Tailwind's own curve.
const EASE: Easing = Easing::CubicBezier(CubicBezier::new(0.4, 0.0, 0.2, 1.0));
/// `text-tool` in the mono face.
const TOOL: TextStyle = type_::TOOL.mono();

type OnToggle<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;

/// The colour of a unified diff's line. Headers first: `---` and `+++` would
/// read as a line removed and one added.
fn ink(look: &Theme, line: &str) -> Color {
    let c = &look.c;
    if line.starts_with("@@") {
        c.accent_thinking
    } else if line.starts_with("+++") || line.starts_with("---") {
        fade(c.muted_foreground, 0.6)
    } else if line.starts_with('+') {
        c.accent_add
    } else if line.starts_with('-') {
        c.destructive
    } else {
        c.muted_foreground
    }
}

fn diff(look: &Theme, diff: &str) -> El {
    let lines = diff.split('\n').enumerate().map(|(at, line)| {
        let shown = if line.is_empty() { " " } else { line };
        text(shown.to_string())
            .key(at.to_string())
            .font(TOOL)
            .color(ink(look, line))
            .nowrap()
            .selectable(true)
    });
    let lines = col()
        .key("lines")
        .items_start()
        .px(10.0)
        .py(8.0)
        .selection_group(true)
        .children(lines);
    row()
        .key("diff")
        .w_full()
        .scroll_x()
        .radius(radius::MD)
        .fill(look.var("--surface-raised"))
        .child(lines)
}

/// The last two parts of a path (`shortenPath`).
fn shorten(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [.., folder, name] if parts.len() > 2 => format!("{folder}/{name}"),
        _ => path.into(),
    }
}

/// The diffs of a patch, inside the row of the tool that made it. A lone edit is
/// its diff and nothing else, since that row names the file already; several get
/// a line each, `toggle` given the key of the one pressed.
pub fn file_edits<S: 'static>(
    look: &Theme,
    edits: &[FileEdit],
    open: &EditsOpen,
    toggle: impl Fn(&mut S, &str, &mut Tx) + 'static,
) -> Option<El> {
    let list = col().w_full().gap(6.0).instant_changes();
    match edits {
        [] => None,
        [edit] => Some(list.children(edit.unified_diff.as_deref().map(|text| diff(look, text)))),
        edits => {
            let toggle: OnToggle<S> = Rc::new(toggle);
            Some(list.children(edits.iter().map(|edit| named(look, edit, open, toggle.clone()))))
        }
    }
}

fn named<S: 'static>(look: &Theme, edit: &FileEdit, open: &EditsOpen, toggle: OnToggle<S>) -> El {
    let key = edit.key();
    let open = open.0.contains(&key);
    let body = edit.unified_diff.as_deref();
    let name = text(shorten(&edit.path))
        .key("path")
        .font(type_::CHAT.mono())
        .color(fade(look.c.foreground, 0.8))
        .min_w(0.0)
        .truncate()
        .help(edit.path.clone());
    let eased = Anim::from(Curve::tween(0.15, EASE));
    let chevron = body.map(|_| {
        icon(&lucide::CHEVRON_RIGHT, 12.0)
            .key("chevron")
            .shrink_by(0.0)
            .color(look.c.muted_foreground)
            .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
            .rotate_motion(eased)
            .group_opacity(if open { 1.0 } else { 0.0 }, 1.0)
            .group_motion(eased, eased)
    });
    let button = row()
        .key("button")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(name)
        .children(chevron);
    let button = match body {
        None => button.disabled(true),
        Some(_) => {
            let key = key.clone();
            button
                .role("button")
                .expanded(open)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut S, tx: &mut Tx| toggle(s, &key, tx))
        }
    };
    col()
        .key(key)
        .w_full()
        .gap(6.0)
        .hover_group()
        .child(button)
        .children(body.filter(|_| open).map(|text| diff(look, text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_is_not_a_change() {
        let look = Theme::new(ui_theme::Palette::Default, true, false);
        let c = look.c;
        assert_eq!(ink(&look, "@@ -1 +1 @@"), c.accent_thinking);
        assert_eq!(ink(&look, "+++ b/x"), fade(c.muted_foreground, 0.6));
        assert_eq!(ink(&look, "--- a/x"), fade(c.muted_foreground, 0.6));
        assert_eq!(ink(&look, "+one"), c.accent_add);
        assert_eq!(ink(&look, "-one"), c.destructive);
        assert_eq!(ink(&look, " one"), c.muted_foreground);
    }

    #[test]
    fn a_path_keeps_its_last_two_parts() {
        assert_eq!(shorten("/a/b/c.rs"), "b/c.rs");
        assert_eq!(shorten("/b/c.rs"), "/b/c.rs");
        assert_eq!(shorten("c.rs"), "c.rs");
    }

    #[test]
    fn edits_start_shut() {
        let edit = FileEdit {
            path: "a.rs".into(),
            change: "update".into(),
            unified_diff: None,
        };
        let mut open = EditsOpen::default();
        open.toggle(&edit.key());
        assert!(open.0.contains("a.rs-update"));
        open.toggle(&edit.key());
        assert_eq!(open, EditsOpen::default());
    }
}

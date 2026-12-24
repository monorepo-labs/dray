//! The branch a session's work lands on, with the git mark; a click copies the
//! working directory (`BranchButton.tsx`).

use dray_proto::is_scratch_path;
use rune::{Cursor, El, Tx, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Copied, focus_ring};
use ui_base::store::place;
use ui_base::{App, radius, type_};

/// The folder last copied.
#[derive(Default)]
pub struct State(pub Copied);

/// Whether `cwd` is one of Dray's own trees, read off the folder rather than the
/// branch, which a reader can rename to anything.
fn is_worktree(cwd: &str) -> bool {
    cwd.contains("/.claude/worktrees/")
}

/// What is drawn: the mark already says worktree, and the name is the part worth the room.
fn shown_name(branch: &str) -> &str {
    branch.strip_prefix("worktree-").unwrap_or(branch)
}

/// The button for `session`'s work, or `None` for one that works in no repo.
pub fn of(app: &App, session: &str) -> Option<El> {
    let item = app.store.session(session)?;
    if is_scratch_path(&item.cwd) || app.store.bot_at(&item.cwd).is_some() {
        return None;
    }
    // The pull request's own branch is git's reading. The index remembers one.
    let on_screen = app.nav.session.as_deref() == Some(session);
    let read = ui_prs::prs(app, ui_prs::TASK_VIEW).prs.first().filter(|_| on_screen);
    let branch = ui_prs::session_branch(item, read.map(|pr| pr.head_ref_name.as_str()))?;
    Some(button(app, &branch, &item.cwd))
}

fn button(app: &App, branch: &str, cwd: &str) -> El {
    let look = app.look();
    // Off this machine the folder is `dray://server/path`, and a terminal takes only the path.
    let path = place::split(cwd).1.to_string();
    let copied = app.part::<State>().is_some_and(|s| s.0.is(&path));
    let worktree = is_worktree(cwd);
    let name = shown_name(branch);
    let mark = match (copied, worktree) {
        (true, _) => &lucide::CHECK,
        (_, true) => &lucide::FOLDER_GIT2,
        _ => &dray::GIT_BRANCH,
    };
    let ink = |e: El| e.color(look.c.muted_foreground).group_color(look.c.foreground);
    let e = row()
        .key("branch")
        .role("button")
        .label(format!("Copy the working directory, {path}"))
        // Shrinks, as a worktree's name is long and unbounded: fixed, it drew
        // over the tabs rather than giving up width.
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(4.0)
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .hover_group()
        .on_press(move |_: &mut App, tx: &mut Tx| {
            App::copy(path.clone(), path.clone(), tx, |app| &mut app.part_mut::<State>().0);
        })
        .child(ink(icon(mark, 14.0)))
        .child(ink(text(name).key("name").font(type_::UI)).truncate().min_w(0.0));
    let e = if copied {
        e.help("Copied")
    } else {
        // What it is and what the click does, not the path: a long one drawn on
        // every hover buries both. The name whole only where the row cut it.
        let kind = if worktree { "Worktree" } else { "Branch" };
        let hint = format!("{kind} · click to copy the working directory");
        e.help_when_descendant_truncated("name", name, Some(&hint))
    };
    // Beside the panel's toggle, where a tip opening on the way there covers it.
    focus_ring(look, e.help_delay(0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_is_read_off_the_folder() {
        assert!(is_worktree("/home/me/proj/.claude/worktrees/short-one"));
        assert!(!is_worktree("/home/me/proj"));
    }

    #[test]
    fn only_a_leading_worktree_prefix_goes() {
        assert_eq!(shown_name("worktree-ivory-plum"), "ivory-plum");
        assert_eq!(shown_name("fix/worktree-names"), "fix/worktree-names");
        assert_eq!(shown_name("main"), "main");
    }
}

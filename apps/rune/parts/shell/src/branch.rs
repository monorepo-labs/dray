//! The branch a session's work lands on, with the git mark; a click copies the
//! working directory (`BranchButton.tsx`).

use rune::{Cursor, El, Tx, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::focus_ring;
use ui_base::store::place;
use ui_base::{App, radius, type_};

/// How long the check stands in for the mark (`useCopied`).
const COPIED_SECS: f64 = 1.6;

/// The folder last copied, and when its check comes off again.
#[derive(Default)]
pub struct Copied {
    path: Option<(String, f64)>,
}

/// Takes the check off once it has had its time. True where it did.
pub fn expire(app: &mut App, now: f64) -> bool {
    let copied = app.part_mut::<Copied>();
    let done = copied.path.as_ref().is_some_and(|(_, until)| now >= *until);
    if done {
        copied.path = None;
    }
    done
}

/// Whether `cwd` is one of Dray's own trees, read off the folder rather than the
/// branch, which a reader can rename to anything.
fn is_worktree(cwd: &str) -> bool {
    cwd.contains("/.claude/worktrees/")
}

/// What is drawn: the mark already says worktree, and the name is the part worth the room.
fn shown_name(branch: &str) -> &str {
    branch.strip_prefix("worktree-").unwrap_or(branch)
}

pub fn button(app: &App, branch: &str, cwd: &str) -> El {
    let look = app.look();
    // Off this machine the folder is `dray://server/path`, and a terminal takes only the path.
    let path = place::split(cwd).1.to_string();
    let copied = app
        .part::<Copied>()
        .and_then(|c| c.path.as_ref())
        .is_some_and(|(copied, _)| *copied == path);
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
            let mark = path.clone();
            tx.copy_then(path.clone(), move |app: &mut App, done, tx| match done {
                Ok(()) => {
                    let until = tx.clock() + COPIED_SECS;
                    app.part_mut::<Copied>().path = Some((mark, until));
                    tx.wake_at(until);
                }
                Err(e) => log::warn!("failed to copy: {e:?}"),
            });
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

    #[test]
    fn the_check_comes_off_after_its_time() {
        let mut app = App::bare();
        app.part_mut::<Copied>().path = Some(("/a".into(), 1.6));
        assert!(!expire(&mut app, 1.5));
        assert!(expire(&mut app, 1.6));
        assert!(!expire(&mut app, 1.7));
    }
}

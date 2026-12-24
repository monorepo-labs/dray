//! What git says of a checkout (`hooks/useWorkStatus.ts`): one read that the
//! handoff row and the branch a pull request is looked up by both draw from.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::{App, Reply, error_text, json};

use crate::pr::session_branch;

/// The half of the server's `WorkStatus` a screen reads.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkStatus {
    /// Uncommitted paths.
    pub dirty: u32,
    /// `None` on a detached HEAD and outside a repo.
    pub branch: Option<String>,
    /// The branch the work would land on, short of its remote. `None` with no remote to ask.
    pub default_branch: Option<String>,
    /// Commits the default branch lacks. `None` is "couldn't tell", not zero.
    pub ahead_of_base: Option<u32>,
}

/// By directory, kept so coming back to a task draws at once.
#[derive(Default)]
struct Works {
    held: HashMap<String, WorkStatus>,
    /// Those whose last read failed: nothing is drawn from one until it is come back to.
    lost: HashSet<String>,
    /// The newest read of each directory, so an older one landing late says nothing.
    asked: HashMap<String, u64>,
    count: u64,
}

/// The last answer about `cwd`. `None` until one lands, or where the last read failed.
pub fn work_status<'a>(app: &'a App, cwd: &str) -> Option<&'a WorkStatus> {
    let works = app.part::<Works>()?;
    works.held.get(cwd).filter(|_| !works.lost.contains(cwd))
}

/// The branch the task on screen works on, by git's own reading of its folder,
/// or as the index recorded it until that lands.
pub fn branch_here(app: &App, item: &SessionIndexItem) -> Option<String> {
    let read = work_status(app, &item.cwd).and_then(|w| w.branch.as_deref());
    session_branch(item, read)
}

/// Asks git about `cwd` as the reader arrives at it, drawing its last good answer till then.
pub fn arrive_at_work(app: &mut App, cwd: &str) {
    app.part_mut::<Works>().lost.remove(cwd);
    read_work(app, cwd);
}

/// Asks git about `cwd` again.
pub fn read_work(app: &mut App, cwd: &str) {
    let works = app.part_mut::<Works>();
    works.count += 1;
    let ask = works.count;
    works.asked.insert(cwd.into(), ask);
    let cwd = cwd.to_string();
    app.call("work_status", json!({ "cwd": cwd }), move |app, reply, _| {
        land(app.part_mut::<Works>(), cwd, ask, reply);
    });
}

fn land(works: &mut Works, cwd: String, ask: u64, reply: Reply) {
    if works.asked.get(&cwd) != Some(&ask) {
        return;
    }
    let read = reply.and_then(|v| serde_json::from_value(v).map_err(|e| json!(e.to_string())));
    match read {
        Ok(status) => {
            works.lost.remove(&cwd);
            works.held.insert(cwd, status);
        }
        // The server never refuses this one, so it is the link that failed.
        Err(e) => {
            log::warn!("work status: {}", error_text(&e));
            works.lost.insert(cwd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(app: &mut App, reply: Reply) {
        app.replies(&[("work_status", reply)]);
        read_work(app, "/r");
    }

    #[test]
    fn an_answer_is_kept_by_its_directory_and_a_failed_read_hides_it() {
        let mut app = App::bare();
        assert_eq!(work_status(&app, "/r"), None);
        read(
            &mut app,
            Ok(json!({ "dirty": 2, "branch": "b", "upstream": null, "ahead": 0 })),
        );
        let held = work_status(&app, "/r").unwrap();
        assert_eq!((held.dirty, held.branch.as_deref()), (2, Some("b")));
        assert_eq!((held.default_branch.as_ref(), held.ahead_of_base), (None, None));
        assert_eq!(work_status(&app, "/other"), None);
        read(&mut app, Err(json!("offline")));
        assert_eq!(work_status(&app, "/r"), None);
        app.replies(&[("work_status", ui_base::snapshot::WAITING)]);
        arrive_at_work(&mut app, "/r");
        assert_eq!(
            work_status(&app, "/r").map(|w| w.dirty),
            Some(2),
            "kept for coming back"
        );
    }

    #[test]
    fn the_branch_is_gits_own_and_the_recorded_one_until_that_lands() {
        let mut app = App::bare();
        ui_base::fixture::world(&mut app);
        let mut item = app.store.session("idle").unwrap().clone();
        (item.cwd, item.branch) = ("/r".into(), Some("main".into()));
        assert_eq!(branch_here(&app, &item).as_deref(), Some("main"));
        read(&mut app, Ok(json!({ "dirty": 0, "branch": "feature/limits" })));
        assert_eq!(branch_here(&app, &item).as_deref(), Some("feature/limits"));
    }

    #[test]
    fn an_older_read_landing_late_says_nothing() {
        let mut works = Works::default();
        works.asked.insert("/r".into(), 2);
        land(&mut works, "/r".into(), 2, Ok(json!({ "dirty": 0 })));
        land(&mut works, "/r".into(), 1, Ok(json!({ "dirty": 5 })));
        land(&mut works, "/r".into(), 1, Err(json!("offline")));
        assert_eq!(works.held["/r"].dirty, 0);
        assert!(works.lost.is_empty());
    }
}

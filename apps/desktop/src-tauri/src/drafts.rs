use std::collections::HashMap;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::{
    events::ApprovalPolicy,
    models::{Effort, ModelId},
    session::Harness,
    store::{get_home_app_dir, read_json, write_atomic},
    Fail,
};

/// A task written but not started, in `drafts.json` beside the index rather
/// than in it: an older build reading a draft there would draw a session with
/// no conversation behind it, and resuming one fails.
///
/// The file holds JSON and is read and written as JSON, so a draft carrying a
/// pick this build cannot spell is kept whole rather than failing the file —
/// the trap the index's own enums keep falling in. [`StoredDraft`] is the shape
/// for the places that have to read the picks; it matches `Draft` in
/// `useDrafts.ts` field for field.
static DRAFTS_LOCK: Mutex<()> = Mutex::const_new(());

/// Drafts removed this run. An autosave already queued when the CLI removes or
/// starts its draft would otherwise write it straight back.
static TAKEN: std::sync::Mutex<Option<Taken>> = std::sync::Mutex::new(None);

/// Each removed id with the newest save refused for it. The app is told such a
/// save landed, so this is the only copy if the start fails.
#[derive(Default)]
struct Taken(HashMap<String, Option<Value>>);

impl Taken {
    fn take(&mut self, id: &str) {
        self.0.insert(id.to_owned(), None);
    }

    /// Whether `draft` was taken, keeping the save if so.
    fn refuses(&mut self, id: &str, draft: &Value) -> bool {
        match self.0.get_mut(id) {
            Some(refused) => {
                *refused = Some(draft.clone());
                true
            }
            None => false,
        }
    }

    /// Lets `id` be saved again, answering what goes back in the file.
    fn give_back(&mut self, id: &str, held: Value) -> Value {
        self.0.remove(id).flatten().unwrap_or(held)
    }
}

fn with_taken<T>(f: impl FnOnce(&mut Taken) -> T) -> T {
    f(TAKEN.lock().unwrap().get_or_insert_default())
}

/// Emitted when the CLI changes the list, so the sidebar follows without the
/// reader asking. The app's own writes need none: the frontend made them.
pub const DRAFTS_CHANGED: &str = "drafts_changed";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredDraft {
    pub id: String,
    pub prompt: String,
    pub project_path: String,
    pub harness: Harness,
    pub model: ModelId,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
    pub use_worktree: bool,
    /// Where the worktree starts, from `dray draft new --base`: a session id,
    /// branch or ref, resolved when the draft starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub created: String,
}

async fn drafts_path() -> Result<std::path::PathBuf> {
    Ok(get_home_app_dir().await?.join("drafts.json"))
}

/// Caller holds `DRAFTS_LOCK`: the file is rewritten whole.
async fn write_drafts(drafts: &[Value]) -> Result<()> {
    write_atomic(&drafts_path().await?, serde_json::to_string(drafts)?).await
}

fn id_of(draft: &Value) -> Option<&str> {
    draft.get("id")?.as_str()
}

async fn read_drafts() -> Result<Vec<Value>> {
    read_json(&drafts_path().await?).await
}

/// Every saved draft, in the order they were first saved, bar one being
/// started: it stays in the file until its session holds the prompt.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_drafts() -> Result<Vec<Value>, Fail> {
    let mut drafts = read_drafts().await?;
    drafts.retain(|d| !id_of(d).is_some_and(|id| with_taken(|t| t.0.contains_key(id))));
    Ok(drafts)
}

/// The drafts this build can read the picks of. One it cannot is left out of
/// the answer and left alone in the file.
pub async fn stored() -> Result<Vec<StoredDraft>> {
    Ok(list_drafts()
        .await?
        .into_iter()
        .filter_map(|d| serde_json::from_value(d).ok())
        .collect())
}

/// Writes a draft, replacing the one with the same `id` or adding it at the end.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn save_draft(draft: Value) -> Result<(), Fail> {
    let id = id_of(&draft).ok_or_else(|| anyhow!("a draft needs an id"))?.to_owned();
    let _guard = DRAFTS_LOCK.lock().await;
    if with_taken(|t| t.refuses(&id, &draft)) {
        return Ok(());
    }
    Ok(put(&id, draft).await?)
}

/// Caller holds `DRAFTS_LOCK`.
async fn put(id: &str, draft: Value) -> Result<()> {
    let mut drafts = read_drafts().await?;
    match drafts.iter_mut().find(|d| id_of(d) == Some(id)) {
        Some(existing) => *existing = draft,
        None => drafts.push(draft),
    }
    write_drafts(&drafts).await
}

/// Removes a draft. An unknown id is not an error: the send that turns a
/// draft into a session and the reader's own delete can both reach here.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn delete_draft(id: String) -> Result<(), Fail> {
    let _guard = DRAFTS_LOCK.lock().await;
    let mut drafts = read_drafts().await?;
    let before = drafts.len();
    drafts.retain(|d| id_of(d) != Some(&id));
    if drafts.len() < before {
        write_drafts(&drafts).await?;
        with_taken(|t| t.take(&id));
    }
    Ok(())
}

/// Takes a draft off the list for a start and hands back what it held, or
/// `None` where there was none. The file keeps it until [`started`]: a server
/// stopped in between, cloning a project say, would lose the only copy.
pub async fn take(id: &str) -> Result<Option<Value>> {
    let _guard = DRAFTS_LOCK.lock().await;
    let draft = list_drafts().await?.into_iter().find(|d| id_of(d) == Some(id));
    if draft.is_some() {
        with_taken(|t| t.take(id));
    }
    Ok(draft)
}

/// Removes a draft [`take`] held, its session now holding the prompt.
pub async fn started(id: &str) -> Result<()> {
    let _guard = DRAFTS_LOCK.lock().await;
    let mut drafts = read_drafts().await?;
    drafts.retain(|d| id_of(d) != Some(id));
    write_drafts(&drafts).await
}

/// Puts back a draft [`take`] held, for a start that failed, with any edit
/// saved meanwhile. One lock over both halves, so no autosave lands between
/// them to be overwritten.
pub async fn restore(held: Value) -> Result<()> {
    let id = id_of(&held).unwrap_or_default().to_owned();
    let _guard = DRAFTS_LOCK.lock().await;
    let draft = with_taken(|t| t.give_back(&id, held));
    put(&id, draft).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An autosave sent just before `dray draft start` took the draft lands
    /// just after: refused, then lost once the failed start put the older copy
    /// back (#417).
    #[test]
    fn a_failed_start_gives_back_the_newest_edit() {
        let held = json!({ "id": "a", "prompt": "fix the" });
        let mut taken = Taken::default();

        assert!(!taken.refuses("a", &held));
        taken.take("a");
        assert!(taken.refuses("a", &json!({ "id": "a", "prompt": "fix the login" })));
        assert!(taken.refuses("a", &json!({ "id": "a", "prompt": "fix the login loop" })));
        assert!(!taken.refuses("b", &json!({ "id": "b" })));
        assert_eq!(taken.give_back("a", held.clone())["prompt"], "fix the login loop");
        assert!(!taken.refuses("a", &held));

        taken.take("a");
        assert_eq!(taken.give_back("a", held.clone()), held);
    }
}

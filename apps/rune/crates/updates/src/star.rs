//! Asking for a star on GitHub after a merge made in the app (`star.rs`,
//! `useStarPrompt.ts`): after the first merge and, where that did not end in a
//! star, once more after the tenth. The count is in the same `star-prompt.json`
//! the React app keeps, so moving between the two never asks twice.

use std::path::PathBuf;
use std::time::Duration;

use dray_core::{binpath, store};
use rune::Tx;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ui_base::{App, Reply};

use crate::host::host;

const REPO: &str = "monorepo-labs/dray";

/// The merge counts each ask waits for, in order.
const ASK_AT: [u32; 2] = [1, 10];

/// `gh` waits on the network with no deadline of its own, and runs under the
/// file lock here, so a stalled one would hold every later merge's count.
const GH_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    merges: u32,
    asked: u32,
    starred: bool,
}

/// Whether the next ask's merge count is reached.
fn due(kept: &Kept) -> bool {
    let at = ASK_AT.get(kept.asked as usize);
    !kept.starred && at.is_some_and(|&at| kept.merges >= at)
}

async fn path() -> Option<PathBuf> {
    Some(store::config_dir().await.ok()?.join("star-prompt.json"))
}

async fn load() -> Kept {
    let Some(path) = path().await else {
        return Kept::default();
    };
    let raw = tokio::fs::read(path).await.ok();
    raw.and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

async fn save(kept: &Kept) {
    let (Some(path), Ok(json)) = (path().await, serde_json::to_vec(kept)) else {
        return;
    };
    if let Err(e) = store::write_atomic(&path, json).await {
        log::warn!("could not save {}: {e}", path.display());
    }
}

/// `gh api` on Dray's star, against github.com whatever `GH_HOST` says, since
/// that is where the card sends the reader.
async fn star_api(method: &str) -> Result<(), String> {
    let gh = binpath::gh().await.ok_or("gh is not installed")?;
    let mut command = tokio::process::Command::new(gh);
    #[cfg(windows)]
    command.creation_flags(dray_core::platform::CREATE_NO_WINDOW);
    let call = command
        .args(["api", "--hostname", "github.com", "-X", method])
        .arg(format!("user/starred/{REPO}"))
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .kill_on_drop(true)
        .output();
    let done = tokio::time::timeout(GH_TIMEOUT, call)
        .await
        .map_err(|_| "gh timed out")?;
    let done = done.map_err(|e| format!("could not run gh: {e}"))?;
    let said = || String::from_utf8_lossy(&done.stderr).trim().to_string();
    done.status.success().then_some(()).ok_or_else(said)
}

/// Whether the reader's `gh` login has starred Dray, or `None` where it could
/// not say. The API answers 204 or 404.
async fn has_starred() -> Option<bool> {
    match star_api("GET").await {
        Ok(()) => Some(true),
        Err(e) if e.contains("HTTP 404") => Some(false),
        Err(_) => None,
    }
}

/// Counts a merge and answers whether to ask now. An ask is spent the moment it
/// is answered true, so quitting with the card open counts as asked.
async fn count_merge() -> Reply {
    let _guard = store::lock_across_processes("star-prompt").await;
    let mut kept = load().await;
    kept.merges = kept.merges.saturating_add(1);
    let mut ask = due(&kept);
    // Unknown still asks: Star falls back to opening the repo page.
    if ask && has_starred().await == Some(true) {
        kept.starred = true;
        ask = false;
    }
    kept.asked += ask as u32;
    save(&kept).await;
    Ok(ask.into())
}

async fn give_star() -> Reply {
    star_api("PUT").await?;
    let _guard = store::lock_across_processes("star-prompt").await;
    let kept = Kept {
        starred: true,
        ..load().await
    };
    save(&kept).await;
    Ok(Value::Null)
}

#[derive(Default)]
struct Prompt(bool);

/// Counts a merge made in the app, raising the star card where one is due.
/// Silent on failure: the merge already landed.
pub fn note_merge(app: &mut App) {
    host(
        app,
        "note_merge_for_star",
        json!({}),
        count_merge(),
        |app, reply, tx| {
            if reply.is_ok_and(|ask| ask == true) {
                tx.animated();
                app.part_mut::<Prompt>().0 = true;
            }
        },
    );
}

/// Whether the star card is up.
pub fn prompted(app: &App) -> bool {
    app.part::<Prompt>().is_some_and(|p| p.0)
}

pub fn close(app: &mut App) {
    app.part_mut::<Prompt>().0 = false;
}

/// Stars Dray as the reader's `gh` login, and hands `land` whether it took.
pub fn star(app: &mut App, land: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static) {
    host(app, "star_dray", json!({}), give_star(), |app, reply, tx| {
        if reply.is_ok() {
            app.call("track_feature", json!({ "feature": "github_starred" }), |_, _, _| {});
        }
        land(app, reply.is_ok(), tx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(merges: u32, asked: u32) -> Kept {
        let starred = false;
        Kept { merges, asked, starred }
    }

    #[test]
    fn asks_on_the_first_merge_then_the_tenth_then_never() {
        assert!(!due(&at(0, 0)));
        assert!(due(&at(1, 0)));
        assert!(!due(&at(2, 1)));
        assert!(!due(&at(9, 1)));
        assert!(due(&at(10, 1)));
        assert!(!due(&at(11, 2)));
        assert!(!due(&at(500, 2)));
    }

    #[test]
    fn a_star_ends_the_asking() {
        let starred = |kept| Kept { starred: true, ..kept };
        assert!(!due(&starred(at(1, 0))));
        assert!(!due(&starred(at(10, 1))));
    }

    #[test]
    fn an_old_or_partial_file_reads_as_defaults() {
        let kept: Kept = serde_json::from_str(r#"{"merges":3}"#).unwrap();
        assert_eq!(kept, at(3, 0));
    }

    #[test]
    fn a_merge_raises_the_card_only_where_one_is_due() {
        for (answer, up) in [(json!(true), true), (json!(false), false)] {
            let mut app = App::bare();
            app.answers(&[("note_merge_for_star", answer)]);
            note_merge(&mut app);
            assert_eq!(prompted(&app), up);
        }
        let mut app = App::bare();
        note_merge(&mut app);
        assert!(!prompted(&app), "a failure says nothing");
    }
}

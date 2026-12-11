//! A task with no project runs in a folder of its own under `<home>/scratch`
//! (#1853). Nothing on the index says "no project": a session is projectless
//! by where it runs, the way a bot's chat is a bot's by its folder, so an older
//! build reading the index loses nothing. [`dray_proto::is_scratch_path`] is
//! the rule every reader asks.

use anyhow::{Context, Result};

use crate::store::get_home_app_dir;

/// The composer's No project pick, which a draft saved on it keeps as its
/// project. `noProjectPick` in `scratch.ts` mints it.
pub const PICK: &str = "/:no-project";

/// Makes a fresh scratch folder for one task and answers its path. Named
/// `<date>-<slug>-<id>`, the slug from the prompt so the folder reads in a
/// file browser. Never removed by Dray: what the agent left there is the
/// reader's.
pub async fn new_dir(hint: &str) -> Result<String> {
    let root = get_home_app_dir().await?.join(dray_proto::SCRATCH_DIR);
    let dir = root.join(name(hint, &chrono::Local::now().format("%Y-%m-%d").to_string()));
    tokio::fs::create_dir_all(&dir).await.with_context(|| format!("could not make {}", dir.display()))?;
    Ok(dunce::canonicalize(&dir).unwrap_or(dir).to_string_lossy().into_owned())
}

/// The folder's name: date, up to five words of the hint, six hex digits.
fn name(hint: &str, date: &str) -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    match slug(hint).as_str() {
        "" => format!("{date}-{}", &id[..6]),
        slug => format!("{date}-{slug}-{}", &id[..6]),
    }
}

/// Lowercase ASCII words joined by hyphens, at most five and 40 characters,
/// so a sentence stays a name and nothing can leave the folder.
fn slug(hint: &str) -> String {
    let words = hint
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(5)
        .map(str::to_ascii_lowercase);
    let mut out = String::new();
    for word in words {
        if out.len() + word.len() + 1 > 40 {
            break;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dray_proto::is_scratch_path;

    #[test]
    fn names_from_the_prompt() {
        let n = name("Plan the Q3 launch: what ships, and when?", "2026-12-07");
        assert!(n.starts_with("2026-12-07-plan-the-q3-launch-what-"), "{n}");
        assert!(is_scratch_path(&format!("/h/.dray/scratch/{n}")), "{n}");
    }

    #[test]
    fn an_empty_hint_still_names_one() {
        let n = name("…", "2026-12-07");
        assert_eq!(n.len(), "2026-12-07-".len() + 6);
        assert!(is_scratch_path(&format!("/h/.dray/scratch/{n}")));
    }

    #[test]
    fn a_slug_cannot_leave_the_folder() {
        assert_eq!(slug("../../etc/passwd"), "etc-passwd");
        assert!(slug(&"word ".repeat(30)).len() <= 40);
    }
}

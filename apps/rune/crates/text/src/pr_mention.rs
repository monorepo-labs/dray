//! The `#` menu's pull request half (`lib/prMention.ts`): which open PRs a query
//! lists, what a pick writes, and what an empty list says.

use dray_core::github::PrMark;

use crate::borrowed::pr_repo_slug;
use crate::space::trim;

/// As deep as the issue list goes.
const LIMIT: usize = 25;

/// `owner/repo#12`, the identifier an issue tag carries, so the send resolves a
/// PR the same way.
pub fn pr_identifier(pr: &PrMark) -> Option<String> {
    Some(format!("{}#{}", pr_repo_slug(&pr.url)?, pr.number))
}

/// `prs` narrowed to those whose number, title or branch holds `query`, in the
/// order given. A number matches from its start, so `#13` finds 1349.
pub fn filter_prs<'a>(prs: impl IntoIterator<Item = &'a PrMark>, query: &str) -> Vec<&'a PrMark> {
    let needle = trim(query).to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&needle);
    prs.into_iter()
        .filter(|pr| {
            needle.is_empty()
                || pr.number.to_string().starts_with(&needle)
                || pr.listing.as_ref().is_some_and(|l| holds(&l.title))
                || holds(&pr.head_ref_name)
        })
        .take(LIMIT)
        .collect()
}

/// What an empty PR list says, in terms of why it is empty. `error` is the
/// `kind` of the server's `PrUnavailable`.
pub fn pr_empty_note(repo: Option<&str>, query: &str, error: Option<&str>) -> &'static str {
    if repo.is_none() {
        return "No GitHub repository here.";
    }
    match error {
        Some("no_cli") => "Install the GitHub CLI to list pull requests.",
        Some("not_authenticated") => "Run `gh auth login` to list pull requests.",
        Some("no_glab") => "Install the GitLab CLI to list merge requests.",
        Some("glab_not_authenticated") => "Run `glab auth login` to list merge requests.",
        Some(_) => "Couldn't read pull requests.",
        None if !trim(query).is_empty() => "No pull request matches that.",
        None => "No open pull requests in this repository.",
    }
}

#[cfg(test)]
mod tests;

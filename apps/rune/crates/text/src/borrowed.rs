//! Rules these files read from React modules another job owns: `lib/mediaPath.ts`
//! (`pictures`), `lib/issue.ts` and `lib/trackerPlugins.ts` (`issue-data`),
//! `lib/slash.ts` (`mentions`), `lib/pr.ts` (`prs`), `lib/transport.ts` (`wire`). They sit under those crates,
//! which can re-export them rather than write a second copy.

use std::sync::LazyLock;

use regex::Regex;

use crate::space::{is_space, trim};

/// This machine's name as a server.
pub const LOCAL: &str = "local";

/// The server a `dray://<server>/path` lives on; a plain path is this machine's.
pub fn server_of_path(path: &str) -> &str {
    path.strip_prefix("dray://")
        .map_or(LOCAL, |rest| rest.split('/').next().unwrap_or(rest))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
}

/// What `path` would draw as, by extension alone. A bare extension (`.png`)
/// names no file.
pub fn media_kind(path: &str) -> Option<MediaKind> {
    let name = path.rsplit('/').next()?;
    let (stem, extension) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    match extension.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Some(MediaKind::Image),
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi" | "m4a" => Some(MediaKind::Video),
        _ => None,
    }
}

/// Punctuation an issue tag can open behind, the set the server's `issue_tags` trims.
pub const OPENERS: [char; 4] = ['(', '[', '"', '\''];

/// `DRA-53`, `owner/repo#12` or `jira:WEB-12` at the head of `text`, spelled as
/// the server's `parse_identifier` does. `installed` says whether an id names a
/// tracker plugin on this server.
pub fn parse_identifier(text: &str, installed: &dyn Fn(&str) -> bool) -> Option<String> {
    static REPO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([A-Za-z0-9][A-Za-z0-9_.-]*(?::[0-9]+)?(?:/[A-Za-z0-9_.-]+)+)#([0-9]+)").expect("a repo tag")
    });
    static LINEAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([A-Za-z][A-Za-z0-9]*)-([0-9]+)").expect("a team tag"));

    if let Some(m) = REPO.captures(text) {
        return Some(format!("{}#{}", gitlab_host_lowered(&m[1]), &m[2]));
    }
    if let Some(address) = parse_plugin_address(text, installed) {
        return Some(address);
    }
    let m = LINEAR.captures(text)?;
    Some(format!("{}-{}", m[1].to_ascii_uppercase(), &m[2]))
}

/// A GitLab repo's leading host lowercased, its path as typed. A GitHub owner
/// never holds a dot, so a dot or port there, over three segments, is a host.
fn gitlab_host_lowered(repo: &str) -> String {
    let (first, rest) = repo.split_once('/').unwrap_or((repo, ""));
    if rest.contains('/') && first.contains(['.', ':']) {
        return format!("{}/{rest}", first.to_ascii_lowercase());
    }
    repo.to_string()
}

/// `jira:WEB-12` at the head of `text`, where that plugin is installed.
pub fn parse_plugin_address(text: &str, installed: &dyn Fn(&str) -> bool) -> Option<String> {
    static ADDRESS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([A-Za-z][A-Za-z0-9]{1,31}):([A-Za-z0-9_.-]+)").expect("a tracker address"));
    let m = ADDRESS.captures(text)?;
    if text[m[0].len()..].starts_with(['/', '#', ':', '@']) {
        return None;
    }
    let id = m[1].to_ascii_lowercase();
    let key = m[2].trim_end_matches(['.', '_', '-']);
    let sound = key.starts_with(|c: char| c.is_ascii_alphanumeric()) && key.len() <= 64;
    (sound && installed(&id)).then(|| format!("{id}:{key}"))
}

/// A sent message's leading command and the rest of it, or `None` for prose.
pub fn parse_slash_command(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('/')?;
    let end = rest.find(is_space).unwrap_or(rest.len());
    if end == 0 || rest.starts_with('/') {
        return None;
    }
    Some((&rest[..end], trim(&rest[end..])))
}

/// The repo a pull request's URL names: `owner/name`, `host/owner/name`, or
/// `gitlab:host/path`.
pub fn pr_repo_slug(url: &str) -> Option<String> {
    static MERGE_REQUEST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^https?://([^/]+)/(.+?)/-/merge_requests/[0-9]+").expect("a merge request's address")
    });
    static PULL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^https?://([^/]+)/([^/]+)/([^/]+)/pull/[0-9]+").expect("a pull request's address")
    });
    if let Some(m) = MERGE_REQUEST.captures(url) {
        return Some(format!("gitlab:{}/{}", m[1].to_lowercase(), &m[2]));
    }
    let m = PULL.captures(url)?;
    let (host, owner, name) = (&m[1], &m[2], &m[3]);
    Some(if host.eq_ignore_ascii_case("github.com") {
        format!("{owner}/{name}")
    } else {
        format!("{host}/{owner}/{name}")
    })
}

#[cfg(test)]
mod tests;

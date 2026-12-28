//! The newest Dray releases on each channel, app and CLI, for update checks.
//!
//! Read off the channel manifests the release workflows write to the
//! `updates` branch, which GitHub Pages serves with no rate limit. GitHub's
//! releases API allows 60 unauthenticated reads an hour per address, shared by
//! every server and installer behind it, and a 403 there took a server's
//! Update button with it. The API is only the fallback for a manifest that
//! failed, sent the reader's gh token where there is one and left alone after
//! a refusal until GitHub's reset.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

const MANIFESTS: &str = "https://monorepo-labs.github.io/dray";
const API: &str = "https://api.github.com/repos/monorepo-labs/dray/releases?per_page=100";

/// Beta's feed for the app. `beta.json` stays at the last `1.0.0-beta.N` for
/// good: a build from before that one takes nothing numbered lower.
pub const APP_BETA: &str = "rune-beta.json";

/// Where a version of the app sorts. The first betas of the new one were
/// `1.0.0-beta.N`, and 0.53.0 is what came after them.
pub fn place(v: &semver::Version) -> semver::Version {
    if (v.major, v.minor, v.patch) != (1, 0, 0) || !v.pre.starts_with("beta.") {
        return v.clone();
    }
    semver::Version::parse(&format!("0.53.0-0.{}", v.pre)).unwrap_or_else(|_| v.clone())
}

/// Whether `v` is the Tauri app's, which ends below 0.53.0.
pub fn is_tauri(v: &semver::Version) -> bool {
    place(v) < semver::Version::parse("0.53.0-0").expect("a version")
}

/// The newest releases out, each channel's: CLI ones, which a `dray-serve`
/// ships in, and app ones, which another Mac's Dray.app serves from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Releases {
    pub stable: Option<semver::Version>,
    pub beta: Option<semver::Version>,
    pub app_stable: Option<semver::Version>,
    pub app_beta: Option<semver::Version>,
}

impl Releases {
    /// From GitHub's tags, the way install.sh reads them: `cli-v` or `v` and a
    /// version, a prerelease one being a beta. Newest by semver, so a beta
    /// sorts below its own release.
    pub fn from_tags<'a>(tags: impl Iterator<Item = &'a str>) -> Self {
        let mut out = Releases::default();
        for tag in tags {
            let (cli, rest) = match tag.strip_prefix("cli-v") {
                Some(rest) => (true, rest),
                None => match tag.strip_prefix('v') {
                    Some(rest) => (false, rest),
                    None => continue,
                },
            };
            let Ok(v) = semver::Version::parse(rest) else { continue };
            let slot = match (cli, v.pre.is_empty()) {
                (true, true) => &mut out.stable,
                (true, false) => &mut out.beta,
                (false, true) => &mut out.app_stable,
                (false, false) => &mut out.app_beta,
            };
            if slot.as_ref().is_none_or(|have| v > *have) {
                *slot = Some(v);
            }
        }
        out
    }

    /// The newest a server on this channel would install. Beta takes stable
    /// releases too, so whichever is newer.
    pub fn newest(&self, beta: bool, app: bool) -> Option<&semver::Version> {
        let (stable, pre) = if app { (&self.app_stable, &self.app_beta) } else { (&self.stable, &self.beta) };
        if beta { stable.iter().chain(pre).max_by_key(|v| place(v)) } else { stable.as_ref() }
    }

    fn slots(&mut self) -> [&mut Option<semver::Version>; 4] {
        [&mut self.app_stable, &mut self.app_beta, &mut self.stable, &mut self.beta]
    }

    /// Fills every slot still empty from `other`.
    pub fn or(mut self, mut other: Releases) -> Self {
        for (mine, theirs) in self.slots().into_iter().zip(other.slots()) {
            if mine.is_none() {
                *mine = theirs.take();
            }
        }
        self
    }
}

/// Each slot's manifest on the `updates` branch, in [`Releases::slots`] order.
/// A stable release writes both of its kind, a beta only the beta one.
const FILES: [&str; 4] = ["stable.json", APP_BETA, "cli-stable.json", "cli-beta.json"];

/// What could be read, and why anything could not. A failed slot is `None`,
/// so a caller keeping an older reading fills it with [`Releases::or`].
pub async fn read() -> (Releases, Option<String>) {
    read_from(&manifests_url(), &api_url()).await
}

/// A debug build may point both sources elsewhere, which is how a dev run
/// proves the fallback without waiting on GitHub to refuse it.
fn manifests_url() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("DRAY_RELEASE_MANIFESTS") {
        return url;
    }
    MANIFESTS.into()
}

fn api_url() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("DRAY_RELEASES_API") {
        return url;
    }
    API.into()
}

async fn read_from(manifests: &str, api: &str) -> (Releases, Option<String>) {
    let base = manifests.trim_end_matches('/');
    let [a, b, c, d] = FILES.map(|f| manifest(format!("{base}/{f}")));
    let read = tokio::join!(a, b, c, d);
    let read = [read.0, read.1, read.2, read.3];
    let mut out = Releases::default();
    let mut failed = None;
    for (slot, (file, got)) in out.slots().into_iter().zip(FILES.iter().zip(read)) {
        match got {
            Ok(v) => *slot = Some(v),
            Err(e) => failed = failed.or(Some(format!("{file}: {e}"))),
        }
    }
    let Some(why) = failed else { return (out, None) };
    eprintln!("[releases] manifest unread, {why}; asking GitHub's API");
    match from_api(api).await {
        Ok(tags) => (out.or(tags), None),
        Err(e) => (out, Some(e)),
    }
}

/// One manifest's `version`. A missing file is an error like any other: the
/// CLI's manifests start with its first release after they were added.
async fn manifest(url: String) -> Result<semver::Version, String> {
    let body: Value = crate::http()
        .get(&url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let version = body["version"].as_str().ok_or("no version")?;
    semver::Version::parse(version.trim_start_matches('v')).map_err(|e| e.to_string())
}

/// When the API may next be asked, and the wait a further failure doubles.
static BACKOFF: Mutex<Option<(Instant, Duration)>> = Mutex::new(None);
const FIRST_WAIT: Duration = Duration::from_secs(10 * 60);
const LONGEST_WAIT: Duration = Duration::from_secs(6 * 60 * 60);

async fn from_api(url: &str) -> Result<Releases, String> {
    if let Some((until, _)) = *BACKOFF.lock().unwrap_or_else(|e| e.into_inner()) {
        if let Some(left) = until.checked_duration_since(Instant::now()) {
            return Err(format!("GitHub refused the last read; trying again in {} min", left.as_secs().div_ceil(60)));
        }
    }
    let token = gh_token().await;
    let mut answer = api_get(url, token.as_deref()).await;
    // A stale token reads nothing a public repo needs one for.
    if token.is_some() && answer.as_ref().is_ok_and(|r| r.status() == reqwest::StatusCode::UNAUTHORIZED) {
        answer = api_get(url, None).await;
    }
    let failed = |reset: Option<Instant>, why: String| {
        let mut held = BACKOFF.lock().unwrap_or_else(|e| e.into_inner());
        let wait = held.map_or(FIRST_WAIT, |(_, w)| (w * 2).min(LONGEST_WAIT));
        let until = reset.map_or(Instant::now() + wait, |r| r.max(Instant::now() + FIRST_WAIT));
        *held = Some((until, wait));
        Err(why)
    };
    let response = match answer {
        Ok(r) => r,
        Err(e) => return failed(None, e.to_string()),
    };
    let status = response.status();
    if !status.is_success() {
        let reset = response
            .headers()
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .map(|at| Instant::now() + Duration::from_secs(at).saturating_sub(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()));
        let limited = matches!(status.as_u16(), 403 | 429);
        let why = if limited { format!("GitHub's rate limit ({status})") } else { format!("GitHub answered {status}") };
        return failed(reset, why);
    }
    let list: Vec<Value> = match response.json().await {
        Ok(list) => list,
        Err(e) => return failed(None, e.to_string()),
    };
    *BACKOFF.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(Releases::from_tags(list.iter().filter_map(|r| r["tag_name"].as_str())))
}

async fn api_get(url: &str, token: Option<&str>) -> reqwest::Result<reqwest::Response> {
    let mut request = crate::http().get(url).header("User-Agent", "dray").timeout(Duration::from_secs(10));
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    request.send().await
}

/// The reader's GitHub token: `GH_TOKEN` or `GITHUB_TOKEN`, else gh's login.
/// Raises the API's limit from 60 reads an hour per address to 5000 a user.
async fn gh_token() -> Option<String> {
    for key in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Some(token) = std::env::var(key).ok().filter(|t| !t.trim().is_empty()) {
            return Some(token.trim().to_string());
        }
    }
    let gh = crate::binpath::gh().await?;
    let mut command = tokio::process::Command::new(gh);
    command.args(["auth", "token"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    command.creation_flags(crate::platform::CREATE_NO_WINDOW);
    crate::keyring::keep_quiet(&mut command).await;
    let out = tokio::time::timeout(Duration::from_secs(5), command.output()).await.ok()?.ok()?;
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !token.is_empty()).then_some(token)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers each request by path from `routes`, 404 otherwise, and counts
    /// what it was asked.
    pub(crate) async fn stub(routes: Vec<(&'static str, u16, &'static str)>) -> (String, std::sync::Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let asked = std::sync::Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                log.lock().unwrap().push(path.clone());
                let (status, body) = routes.iter().find(|(p, ..)| path == *p).map_or((404, "{}"), |(_, s, b)| (*s, *b));
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\nx-ratelimit-reset: 0\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (format!("http://{addr}"), asked)
    }

    fn v(s: &str) -> Option<semver::Version> {
        Some(semver::Version::parse(s).unwrap())
    }

    // One test, since BACKOFF is process-wide and the steps depend on it.
    #[tokio::test]
    async fn reads_manifests_and_falls_back_to_the_api_with_a_backoff() {
        // Every manifest there: the API is never asked.
        let (base, asked) = stub(vec![
            ("/stable.json", 200, r#"{"version":"0.43.0"}"#),
            ("/rune-beta.json", 200, r#"{"version":"0.44.0-beta.1"}"#),
            ("/cli-stable.json", 200, r#"{"version":"0.27.0"}"#),
            ("/cli-beta.json", 200, r#"{"version":"0.27.0"}"#),
            ("/api", 403, "{}"),
        ])
        .await;
        let (found, err) = read_from(&base, &format!("{base}/api")).await;
        assert_eq!(err, None);
        assert_eq!(found, Releases { stable: v("0.27.0"), beta: v("0.27.0"), app_stable: v("0.43.0"), app_beta: v("0.44.0-beta.1") });
        assert_eq!(found.newest(true, true), v("0.44.0-beta.1").as_ref());
        assert!(!asked.lock().unwrap().contains(&"/api".to_string()));

        // CLI manifests missing, API refusing: the app's still read, the
        // CLI's said why, and the API left alone on the next read.
        let (base, asked) = stub(vec![("/stable.json", 200, r#"{"version":"0.43.0"}"#), ("/rune-beta.json", 200, r#"{"version":"0.43.0"}"#), ("/api", 403, "{}")]).await;
        let (found, err) = read_from(&base, &format!("{base}/api")).await;
        assert_eq!(found.app_stable, v("0.43.0"));
        assert_eq!(found.stable, None);
        assert!(err.unwrap().contains("rate limit"));
        let (_, err) = read_from(&base, &format!("{base}/api")).await;
        assert!(err.unwrap().contains("trying again"), "backed off");
        assert_eq!(asked.lock().unwrap().iter().filter(|p| *p == "/api").count(), 1);

        // Past the wait, the API fills only what the manifests left empty.
        *BACKOFF.lock().unwrap() = None;
        let (base, _) = stub(vec![
            ("/stable.json", 200, r#"{"version":"0.43.0"}"#),
            ("/rune-beta.json", 200, r#"{"version":"0.43.0"}"#),
            ("/api", 200, r#"[{"tag_name":"cli-v0.27.0"},{"tag_name":"cli-v0.28.0-beta.1"},{"tag_name":"v0.99.0"}]"#),
        ])
        .await;
        let (found, err) = read_from(&base, &format!("{base}/api")).await;
        assert_eq!(err, None);
        assert_eq!(found, Releases { stable: v("0.27.0"), beta: v("0.28.0-beta.1"), app_stable: v("0.43.0"), app_beta: v("0.43.0") });
        assert!(BACKOFF.lock().unwrap().is_none(), "a good read clears the wait");
    }

    #[test]
    fn the_first_betas_sort_right_below_0_53_0() {
        let order = ["0.52.3", "0.52.10", "1.0.0-beta.1", "1.0.0-beta.4", "1.0.0-beta.10", "0.53.0-beta.1", "0.53.0", "0.54.0-beta.1", "0.54.0", "1.0.0", "1.0.1-beta.1"];
        let placed: Vec<_> = order.iter().map(|s| place(&v(s).unwrap())).collect();
        assert!(placed.is_sorted_by(|a, b| a < b), "{placed:?}");
        let tauri: Vec<_> = order.into_iter().filter(|s| is_tauri(&v(s).unwrap())).collect();
        assert_eq!(tauri, ["0.52.3", "0.52.10"]);
        let out = |stable, beta| Releases { app_stable: v(stable), app_beta: v(beta), ..Default::default() }.newest(true, true).cloned();
        assert_eq!(out("0.53.0", "1.0.0-beta.4"), v("0.53.0"));
        assert_eq!(out("0.52.3", "1.0.0-beta.4"), v("1.0.0-beta.4"));
    }

    #[test]
    fn tags_sort_into_their_channels() {
        let out = Releases::from_tags(
            ["v0.29.0", "cli-v0.12.0-beta.2", "cli-v0.11.1", "cli-v0.12.0-beta.10", "cli-v0.9.0", "nonsense"].into_iter(),
        );
        assert_eq!(out.stable, v("0.11.1"));
        assert_eq!(out.beta, v("0.12.0-beta.10"), "numeric, not lexical");
        assert_eq!(out.app_stable, v("0.29.0"));
        assert_eq!(out.newest(false, false), v("0.11.1").as_ref());
        assert_eq!(out.newest(true, false), v("0.12.0-beta.10").as_ref());
        assert_eq!(Releases::from_tags(["v0.42.0"].into_iter()).newest(true, false), None, "an app release is no server's");
    }

    /// Against the live manifests.
    #[tokio::test]
    #[ignore]
    async fn reads_the_live_manifests() {
        let (found, err) = read().await;
        eprintln!("{found:?} {err:?}");
        assert!(found.app_stable.is_some());
    }
}

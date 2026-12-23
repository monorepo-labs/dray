//! The sidebar's marks for many repos in one request (#2394).
//!
//! Every repo with a task on it is read about every 30s, by the sidebar and by the
//! bots' own watch, and GitHub charges a point per query whatever it holds: a
//! server with forty repos spent an hour's budget on marks alone. Reads that
//! arrive together go out as one query, a repo per alias, which costs the same
//! point one repo does.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tokio::sync::oneshot;

type Answer = Result<Vec<PrMark>, String>;

/// One repo's part of the query. The rollup is read off the pull request: under
/// `commits(last:1)` it is a connection per pull request, which GitHub charges
/// a point a repo for.
const REPO: &str = "
  open: pullRequests(states:OPEN,first:100,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{
   number url headRefName headRefOid isDraft mergeable mergeStateStatus reviewDecision
   statusCheckRollup{state contexts{totalCount}}
  }}
  merged: pullRequests(states:MERGED,first:100,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{
   number url headRefName isDraft
  }}
";

/// How long the first read of a batch waits for others asked with it.
const GATHER: std::time::Duration = std::time::Duration::from_millis(25);

/// How much goes in one query, in repos and in the marks they last held. Every
/// repo in it waits for all: measured, one quiet repo takes 0.45s, five 0.8s
/// and ten 1.1s, as long as a busy one, which so goes by itself. The polls
/// start a second early to cover it ([`crate::stalls`], `usePrMarks`).
const REPOS: usize = 5;
const MARKS: usize = 100;

/// What a repo never read yet is taken to hold.
const UNREAD: usize = 20;

struct Ask {
    cwd: String,
    owner: String,
    repo: String,
    reply: oneshot::Sender<Answer>,
}

/// One repo of a batch, with everyone who asked for it.
struct Wanted {
    cwd: String,
    owner: String,
    repo: String,
    replies: Vec<oneshot::Sender<Answer>>,
}

impl Wanted {
    fn key(&self) -> String {
        format!("{}/{}", self.owner, self.repo).to_lowercase()
    }

    fn answer(self, answer: Answer) {
        if let Ok(marks) = &answer {
            // One that had to be read alone stays alone.
            let mut held = held();
            let known = held.entry(self.key()).or_default();
            if *known != ALONE {
                *known = marks.len();
            }
        }
        for reply in self.replies {
            let _ = reply.send(answer.clone());
        }
    }
}

static WAITING: std::sync::Mutex<Vec<Ask>> = std::sync::Mutex::new(Vec::new());

/// How many marks each repo last held, or [`ALONE`].
static HELD: LazyLock<std::sync::Mutex<HashMap<String, usize>>> = LazyLock::new(Default::default);

/// A repo whose batch GitHub gave up on.
const ALONE: usize = usize::MAX;

/// This GitHub (an older Enterprise) can't be asked the batch's way.
static REFUSED: AtomicBool = AtomicBool::new(false);

fn held() -> std::sync::MutexGuard<'static, HashMap<String, usize>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// The marks of the repo `cwd` sits in, read with every other one asked for in
/// the same moment. Never joined to a read already sent: a merge made since
/// would show late.
pub(super) async fn read(cwd: &str) -> Answer {
    let (owner, repo) = slug(cwd).await?;
    let (reply, answer) = oneshot::channel();
    let first = {
        let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        waiting.push(Ask { cwd: cwd.to_string(), owner, repo, reply });
        waiting.len() == 1
    };
    if first {
        tokio::spawn(async {
            tokio::time::sleep(GATHER).await;
            let asks = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()));
            for batch in batches(gather(asks)) {
                tokio::spawn(send(batch));
            }
        });
    }
    answer.await.unwrap_or_else(|_| Err("GitHub could not be asked".to_string()))
}

/// [`repo_slug`], read off the checkout where its one remote leaves nothing to
/// decide: `gh repo view` is a request of its own, per checkout per launch.
async fn slug(cwd: &str) -> Result<(String, String), String> {
    if slug_of(cwd).is_none() && !Path::new(cwd).is_dir() {
        return Err(format!("{cwd} no longer exists."));
    }
    let chosen = ["GH_REPO", "GH_HOST"].iter().any(|name| std::env::var_os(name).is_some());
    if slug_of(cwd).is_none() && !chosen {
        let slug = git::sole_github_slug(cwd).await;
        if let Some((owner, repo)) = slug.as_deref().and_then(|slug| slug.split_once('/')) {
            return Ok((owner.to_string(), repo.to_string()));
        }
    }
    // Asked a few at a time: this is a `gh` and a request each.
    static ASKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    let _one = ASKING.acquire().await;
    repo_slug(cwd).await
}

/// One entry a repo, however many checkouts of it were asked about.
fn gather(asks: Vec<Ask>) -> Vec<Wanted> {
    let mut wanted: Vec<Wanted> = Vec::new();
    for Ask { cwd, owner, repo, reply } in asks {
        let one = Wanted { cwd, owner, repo, replies: vec![reply] };
        match wanted.iter_mut().find(|w| w.key() == one.key()) {
            Some(same) => same.replies.extend(one.replies),
            None => wanted.push(one),
        }
    }
    wanted
}

fn batches(wanted: Vec<Wanted>) -> Vec<Vec<Wanted>> {
    if REFUSED.load(Relaxed) {
        return wanted.into_iter().map(|w| vec![w]).collect();
    }
    let mut batches: Vec<(usize, Vec<Wanted>)> = Vec::new();
    for one in wanted {
        let weight = held().get(&one.key()).copied().unwrap_or(UNREAD);
        match batches.iter_mut().find(|(full, b)| b.len() < REPOS && full.saturating_add(weight) <= MARKS) {
            Some((full, batch)) => {
                *full += weight;
                batch.push(one);
            }
            None => batches.push((weight, vec![one])),
        }
    }
    batches.into_iter().map(|(_, batch)| batch).collect()
}

/// What one query came to.
enum Batch {
    /// Each repo's answer, `None` where it has to be asked again by itself.
    Read(Vec<Option<Answer>>),
    /// Too much for one query, or not a query this GitHub knows.
    Split,
    Failed(String),
}

async fn send(batch: Vec<Wanted>) {
    let read = match REFUSED.load(Relaxed) {
        true => Batch::Split,
        false => ask(&batch).await,
    };
    let answers = match read {
        Batch::Read(answers) => answers,
        Batch::Failed(why) => batch.iter().map(|_| Some(Err(why.clone()))).collect(),
        Batch::Split => {
            if batch.len() > 1 {
                held().extend(batch.iter().map(|w| (w.key(), ALONE)));
            }
            batch.iter().map(|_| None).collect()
        }
    };
    for (wanted, answer) in batch.into_iter().zip(answers) {
        match answer {
            Some(answer) => wanted.answer(answer),
            None => {
                tokio::spawn(async move {
                    let answer = pr_marks_alone(&wanted.cwd, false).await;
                    wanted.answer(answer);
                });
            }
        }
    }
}

async fn ask(batch: &[Wanted]) -> Batch {
    let (mut vars, mut repos) = (Vec::new(), Vec::new());
    let mut args = vec!["api".to_string(), "graphql".to_string()];
    for (n, Wanted { owner, repo, .. }) in batch.iter().enumerate() {
        vars.push(format!("$o{n}:String!,$r{n}:String!"));
        repos.push(format!(" r{n}: repository(owner:$o{n},name:$r{n}){{{REPO} }}"));
        args.extend(["-f".into(), format!("o{n}={owner}"), "-f".into(), format!("r{n}={repo}")]);
    }
    args.extend(["-f".into(), format!("query=query({}){{\n{}\n}}", vars.join(","), repos.join("\n"))]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match gh_output(&batch[0].cwd, &args, None).await {
        Ok(out) => {
            let why = || git::stderr_or(&out, || "gh exited with an error".to_string());
            read_batch(&String::from_utf8_lossy(&out.stdout), batch.len())
                .unwrap_or_else(|unread| judge(if out.status.success() { unread } else { why() }, batch.len()))
        }
        Err(why) => Batch::Failed(why),
    }
}

/// Whether a query that failed whole is worth asking a repo at a time.
fn judge(why: String, repos: usize) -> Batch {
    if why.contains("doesn't exist on type") {
        REFUSED.store(true, Relaxed);
        return Batch::Split;
    }
    match repos > 1 && gave_up(&why) {
        true => Batch::Split,
        false => Batch::Failed(why),
    }
}

/// GitHub's words for a query too heavy to finish.
fn gave_up(why: &str) -> bool {
    ["HTTP 5", "Something went wrong while executing", "esource limits"].iter().any(|said| why.contains(said))
}

#[derive(Deserialize)]
struct BatchAnswer {
    #[serde(default)]
    data: Option<HashMap<String, serde_json::Value>>,
    #[serde(default)]
    errors: Vec<BatchError>,
}

#[derive(Deserialize)]
struct BatchError {
    #[serde(default)]
    message: String,
    /// Starts with the alias of the repo that failed; absent where the whole
    /// query did.
    #[serde(default)]
    path: Option<Vec<serde_json::Value>>,
}

/// `Err` where the answer holds nothing of any repo's own.
fn read_batch(out: &str, repos: usize) -> Result<Batch, String> {
    let answer: BatchAnswer = serde_json::from_str(out).map_err(|e| format!("could not read GitHub's answer: {e}"))?;
    let of = |error: &BatchError| Some(error.path.as_ref()?.first()?.as_str()?.to_string());
    if let Some(whole) = answer.errors.iter().find(|e| of(e).is_none()) {
        return Err(whole.message.clone());
    }
    let Some(mut data) = answer.data else { return Err("GitHub answered with nothing".into()) };
    Ok(Batch::Read(
        (0..repos)
            .map(|n| {
                let alias = format!("r{n}");
                // As `gh` words it, which is what this read alone would say.
                if let Some(error) = answer.errors.iter().find(|e| of(e).as_deref() == Some(&alias)) {
                    return (!gave_up(&error.message)).then(|| Err(format!("gh: {}", error.message)));
                }
                let repo = serde_json::from_value::<Option<MarksRepository>>(data.remove(&alias).unwrap_or_default());
                Some(repo.map(marks_of).map_err(|e| format!("could not read GitHub's answer: {e}")))
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(repo: &str) -> Wanted {
        Wanted { cwd: format!("github:{repo}"), owner: "o".into(), repo: repo.into(), replies: vec![] }
    }

    fn names(batches: Vec<Vec<Wanted>>) -> Vec<Vec<String>> {
        batches.into_iter().map(|b| b.into_iter().map(|w| w.repo).collect()).collect()
    }

    #[test]
    fn a_repo_is_asked_once_and_a_busy_one_by_itself() {
        let ask = |repo: &str| Ask {
            cwd: format!("/{repo}"),
            owner: "O".into(),
            repo: repo.into(),
            reply: oneshot::channel().0,
        };
        let gathered = gather(vec![ask("dedupe-a"), ask("Dedupe-A"), ask("dedupe-b")]);
        assert_eq!(gathered.iter().map(|w| w.replies.len()).collect::<Vec<_>>(), [2, 1]);

        let many: Vec<_> = (0..12).map(|n| wanted(&format!("many-{n}"))).collect();
        assert_eq!(names(batches(many)).iter().map(Vec::len).collect::<Vec<_>>(), [5, 5, 2]);

        held().extend([("o/busy".to_string(), 115), ("o/slow".to_string(), ALONE), ("o/quiet".to_string(), 9)]);
        let split = batches(vec![wanted("quiet"), wanted("busy"), wanted("slow"), wanted("fresh")]);
        assert_eq!(names(split), [vec!["quiet", "fresh"], vec!["busy"], vec!["slow"]]);
    }

    /// One repo gone or closed to this login fails by itself, in the words it
    /// would have failed in alone.
    #[test]
    fn one_repo_failing_leaves_the_others_read() {
        let out = r#"{"data":{"r0":{"open":{"nodes":[
            {"number":7,"url":"u","headRefName":"b","headRefOid":"abc","isDraft":false,"mergeable":"MERGEABLE",
             "mergeStateStatus":"CLEAN","reviewDecision":"","statusCheckRollup":{"state":"PENDING","contexts":{"totalCount":3}}},
            {"number":6,"url":"u","headRefName":"c","headRefOid":"def","isDraft":true,"mergeable":"UNKNOWN",
             "mergeStateStatus":"UNKNOWN","reviewDecision":null,"statusCheckRollup":null}]},
            "merged":{"nodes":[{"number":5,"url":"u","headRefName":"d","isDraft":false}]}},"r1":null,"r2":null},
            "errors":[{"type":"NOT_FOUND","path":["r1"],"message":"Could not resolve to a Repository with the name 'o/x'."},
                      {"path":["r2","open"],"message":"Something went wrong while executing your query."}]}"#;
        let Ok(Batch::Read(answers)) = read_batch(out, 3) else { panic!("not read") };
        let marks = answers[0].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(marks.iter().map(|m| (m.number, m.check_count)).collect::<Vec<_>>(), [(7, Some(3)), (6, Some(0)), (5, None)]);
        assert_eq!(marks[0].checks_state, PrChecksState::Running);
        assert_eq!(
            answers[1].as_ref().unwrap().as_ref().unwrap_err(),
            "gh: Could not resolve to a Repository with the name 'o/x'."
        );
        assert!(answers[2].is_none(), "asked again by itself");
    }

    /// Only a query GitHub gave up on is asked again in parts: a login out of
    /// its budget, or no network, would fail once a repo.
    #[test]
    fn only_a_heavy_query_is_split() {
        let limited = r#"{"errors":[{"type":"RATE_LIMITED","message":"API rate limit exceeded"}]}"#;
        assert_eq!(read_batch(limited, 2).err().as_deref(), Some("API rate limit exceeded"));
        assert!(matches!(judge("API rate limit exceeded".into(), 9), Batch::Failed(_)));
        assert!(matches!(judge("dial tcp: i/o timeout".into(), 9), Batch::Failed(_)));
        assert!(matches!(judge("gh: HTTP 502".into(), 9), Batch::Split));
        assert!(matches!(judge("gh: HTTP 502".into(), 1), Batch::Failed(_)));
        assert!(read_batch("<html>", 2).is_err());
    }
}

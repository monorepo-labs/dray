//! The agent CLIs on a sandbox: which versions, how they stand against each
//! vendor's newest, and updating them there (#2378). Versions are read when a
//! base is saved, so the daily check asks the vendors alone and starts no
//! sandbox until something is behind.

use super::sandbox::Conn;
use super::{exec, AGENTS, AGENT_DIRS};
use crate::agent_updates::{newer, update_args, vendor_latest, version_in};
use crate::harness::Harness;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use ts_rs::TS;

/// Versions by agent, as the wire names it (`claude_code`).
pub type Versions = BTreeMap<String, String>;

/// The agents on a base or the sign-ins sandbox, as last read there and as
/// last measured against their vendors.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseAgents {
    pub on: Versions,
    /// Agents a newer version is out for.
    #[serde(default)]
    pub behind: Vec<String>,
    #[serde(default)]
    #[ts(skip)]
    pub latest: Versions,
    /// The newest version each update was last tried at: a daily check skips
    /// it, so one that failed waits for the next release.
    #[serde(default)]
    #[ts(skip)]
    pub tried: Versions,
    /// The release channel an agent's own settings name, where they do.
    #[serde(default)]
    #[ts(skip)]
    pub channels: Versions,
}

impl BaseAgents {
    /// Takes a fresh read of the sandbox. A try that landed is forgotten, so
    /// a later rebuild onto an older version is updated again.
    pub fn read(&mut self, on: On) {
        self.on = on.versions;
        self.tried.retain(|agent, tried| self.on.get(agent).is_none_or(|have| newer(tried, have)));
        self.channels = on.channels;
        self.measure();
    }

    /// Takes the vendors' answers. One that gave none keeps its last.
    pub fn heard(&mut self, latest: &Versions) {
        self.latest.extend(latest.clone());
        self.measure();
    }

    fn measure(&mut self) {
        self.behind =
            self.on.iter().filter(|(agent, have)| self.latest.get(*agent).is_some_and(|l| newer(l, have))).map(|(a, _)| a.clone()).collect();
    }

    /// Agents behind, short of those already tried at that version unless asked.
    pub fn due(&self, asked: bool) -> Vec<String> {
        self.behind.iter().filter(|a| asked || self.tried.get(*a) != self.latest.get(*a)).cloned().collect()
    }

    /// Notes `agents` as tried at the version now out.
    pub fn trying(&mut self, agents: &[String]) {
        for agent in agents {
            if let Some(latest) = self.latest.get(agent) {
                self.tried.insert(agent.clone(), latest.clone());
            }
        }
    }
}

/// What [`read`] found on a sandbox.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct On {
    pub versions: Versions,
    pub channels: Versions,
}

/// The newest version out for each agent in `on`, all asked at once. An agent
/// whose vendor gave no answer is left out. fx's dev channel is ahead of what
/// its vendor publishes, so it is never measured.
pub async fn vendors(on: &BaseAgents) -> Versions {
    let asked = on.on.iter().filter_map(|(agent, have)| {
        let harness = Harness::from_wire_name(agent)?;
        let channel = on.channels.get(agent).map(String::as_str);
        if harness == Harness::Fx && channel == Some("dev") {
            return None;
        }
        let claude = if channel == Some("stable") { "stable" } else { "latest" };
        Some(async move { Some((agent.clone(), vendor_latest(harness, have, claude).await?)) })
    });
    futures_util::future::join_all(asked).await.into_iter().flatten().collect()
}

/// One line per agent there, `claude_code 2.1.354 (Claude Code)`, then each
/// channel its settings name, `@claude_code stable`. All at once, since each
/// binary takes a second to say it.
const VERSIONS_SH: &str = r#"export PATH="@DIRS@:$HOME/.bun/bin:$PATH"
for pair in $DRAY_BINS; do
  (
    command -v "${pair#*:}" >/dev/null || exit 0
    said=$(timeout 30 "${pair#*:}" --version </dev/null 2>/dev/null | tr '\n' ' ' | cut -c1-200)
    printf '%s %s\n' "${pair%%:*}" "$said"
  ) &
done
wait
c=$(sed -n 's/.*"autoUpdatesChannel"[^"]*"\([a-z]*\)".*/\1/p' "$HOME/.claude/settings.json" 2>/dev/null | head -n 1)
[ -n "$c" ] && echo "@claude_code $c"
c=$(sed -n 's/.*"update_channel"[^"]*"\([a-z]*\)".*/\1/p' "$HOME/.fx/settings.json" 2>/dev/null | head -n 1)
[ -n "$c" ] && echo "@fx $c"
true"#;

/// Runs one agent's own updater, and puts the agent back as it was where it
/// no longer runs after. Kept meanwhile: the package an npm one lives in, else
/// its one file. Exits 0 only where the updater did and the agent still runs;
/// the last line printed is the updater's.
const UPDATE_SH: &str = r#"export PATH="@DIRS@:$HOME/.bun/bin:$PATH"
runs() { timeout 30 "$bin" --version </dev/null >/dev/null 2>&1; }
bin=$(command -v "$DRAY_BIN") || { echo "not installed"; exit 3; }
real=$(readlink -f "$bin"); root=$real
case "$real" in
  */node_modules/*)
    top=${real%%/node_modules/*}/node_modules; rest=${real#"$top"/}
    case "$rest" in
      @*) name=${rest#*/}; root=$top/${rest%%/*}/${name%%/*} ;;
      *) root=$top/${rest%%/*} ;;
    esac ;;
esac
mkdir -p "$HOME/.cache"
keep=$(mktemp -d "$HOME/.cache/dray-agent.XXXXXX") && cp -a --reflink=auto "$root" "$keep/root" || { rm -rf "$keep"; echo "no room to update"; exit 4; }
timeout -k 10 300 "$bin" $DRAY_ARGS </dev/null >"$keep/log" 2>&1; code=$?
if ! runs; then
  rm -rf "$root"; mkdir -p "$(dirname "$root")"; cp -a "$keep/root" "$root"
  runs || { [ "$bin" = "$real" ] || ln -sfn "$real" "$bin"; }
  [ "$code" = 0 ] && code=5
  echo "stopped running after the update" >>"$keep/log"
fi
sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g' "$keep/log" | tr '\r' '\n' | grep -v '^\s*$' | tail -n 1 | cut -c1-300
rm -rf "$keep"
exit $code"#;

/// The agents on sandbox `id`. An agent that won't say its version is left out.
pub async fn read(c: &Conn, id: &str) -> Result<On, String> {
    let bins: Vec<String> =
        AGENTS.iter().filter_map(|a| Some(format!("{}:{}", a.harness?.wire_name(), a.bin))).collect();
    let script = VERSIONS_SH.replace("@DIRS@", AGENT_DIRS);
    let ran = exec(c, id, &script, json!({ "DRAY_BINS": bins.join(" ") }), 90).await?;
    if ran.exit != 0 {
        return Err("Couldn't read the agents' versions.".into());
    }
    Ok(read_lines(&ran.stdout))
}

fn read_lines(out: &str) -> On {
    let mut on = On::default();
    for (agent, said) in out.lines().filter_map(|l| l.trim().split_once(' ')) {
        match (agent.strip_prefix('@'), version_in(said)) {
            (Some(agent), _) => drop(on.channels.insert(agent.into(), said.trim().into())),
            (None, Some(version)) => drop(on.versions.insert(agent.into(), version)),
            _ => {}
        }
    }
    on
}

/// Runs `agent`'s own updater on sandbox `id`. `Err` is the updater's words.
async fn update(c: &Conn, id: &str, agent: &str) -> Result<(), String> {
    let row = AGENTS.iter().find(|a| a.harness.is_some_and(|h| h.wire_name() == agent)).ok_or("not an agent Dray updates")?;
    let args = row.harness.map(update_args).unwrap_or_default().join(" ");
    let script = UPDATE_SH.replace("@DIRS@", AGENT_DIRS);
    let ran = exec(c, id, &script, json!({ "DRAY_BIN": row.bin, "DRAY_ARGS": args }), 420).await?;
    match ran.exit {
        0 => Ok(()),
        _ => Err(Some(ran.stdout.trim()).filter(|s| !s.is_empty()).unwrap_or("its update failed").to_string()),
    }
}

/// How updating a sandbox's agents went.
#[derive(Debug, Default, PartialEq)]
pub struct Updated {
    pub after: On,
    pub moved: Vec<String>,
    /// Agents still where they were, with why.
    pub failed: Vec<(String, String)>,
    /// Agents that ran before and don't now, or went back a version: the
    /// sandbox is worse than it was, so it must not be saved.
    pub broken: Vec<String>,
}

/// Updates each of `agents` on sandbox `id`, one failing holding up no other,
/// then reads every version there again: an update counts only once it shows.
pub async fn update_all(c: &Conn, id: &str, before: &BaseAgents, agents: &[String]) -> Result<Updated, String> {
    let mut said = BTreeMap::new();
    for agent in agents {
        if let Err(e) = update(c, id, agent).await {
            said.insert(agent.clone(), e);
        }
    }
    Ok(judge(before, agents, said, read(c, id).await?))
}

fn judge(before: &BaseAgents, agents: &[String], mut said: BTreeMap<String, String>, after: On) -> Updated {
    let broken = before
        .on
        .iter()
        .filter(|(agent, had)| after.versions.get(*agent).is_none_or(|now| newer(had, now)))
        .map(|(agent, _)| agent.clone())
        .collect();
    let mut done = Updated { broken, ..Default::default() };
    for agent in agents {
        let now = after.versions.get(agent);
        if now.zip(before.on.get(agent)).is_some_and(|(now, had)| newer(now, had)) {
            done.moved.push(agent.clone());
        } else {
            let why = said.remove(agent).unwrap_or_else(|| "the version did not change".into());
            done.failed.push((agent.clone(), why));
        }
    }
    done.after = after;
    done
}

/// An agent as its row names it.
pub fn label(agent: &str) -> &str {
    Harness::from_wire_name(agent).map_or(agent, |h| h.label())
}

impl Updated {
    /// "Claude Code 2.1.354, Codex failed: …", for a job's step.
    pub fn summary(&self) -> String {
        let moved = self.moved.iter().map(|a| format!("{} {}", label(a), self.after.versions.get(a).map_or("", |v| v)));
        moved.chain(self.failed.iter().map(|(a, why)| format!("{} failed: {why}", label(a)))).collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(all: &[(&str, &str)]) -> Versions {
        all.iter().map(|(a, v)| (a.to_string(), v.to_string())).collect()
    }

    fn on(all: &[(&str, &str)]) -> BaseAgents {
        BaseAgents { on: versions(all), ..Default::default() }
    }

    #[test]
    fn a_tried_version_is_due_again_only_when_asked_or_newer() {
        let mut agents = on(&[("claude_code", "2.1.300"), ("codex", "0.170.0")]);
        agents.heard(&versions(&[("claude_code", "2.1.354"), ("codex", "0.170.0")]));
        assert_eq!(agents.due(false), ["claude_code"]);
        agents.trying(&["claude_code".into()]);
        assert!(agents.due(false).is_empty(), "failed once, waits");
        assert_eq!(agents.due(true), ["claude_code"], "asked for");
        assert_eq!(agents.behind, ["claude_code"], "the chip stays");
        agents.heard(&versions(&[("claude_code", "2.1.355")]));
        assert_eq!(agents.due(false), ["claude_code"], "a newer one is a new try");
        agents.trying(&["claude_code".into()]);
        agents.read(On { versions: versions(&[("claude_code", "2.1.355")]), ..Default::default() });
        agents.read(On { versions: versions(&[("claude_code", "2.1.300")]), ..Default::default() });
        assert_eq!(agents.due(false), ["claude_code"], "it landed, then a rebuild brought an old one");
        // A vendor that gave no answer keeps its last.
        agents.heard(&Versions::new());
        assert_eq!(agents.behind, ["claude_code"]);
    }

    #[test]
    fn version_lines_read_with_their_channels() {
        let read = read_lines("codex codex-cli 0.174.0 \nclaude_code 2.1.354 (Claude Code) \nomp \n@claude_code stable\n");
        assert_eq!(read.versions, versions(&[("claude_code", "2.1.354"), ("codex", "0.174.0")]));
        assert_eq!(read.channels, versions(&[("claude_code", "stable")]));
    }

    #[test]
    fn one_failure_leaves_the_others_and_a_lost_agent_is_broken() {
        let before = on(&[("claude_code", "2.1.300"), ("codex", "0.170.0"), ("pi", "1.8.0")]);
        let asked = ["claude_code".to_string(), "codex".to_string()];
        let said = BTreeMap::from([("codex".to_string(), "npm error EACCES".to_string())]);
        let after = On { versions: versions(&[("claude_code", "2.1.354"), ("codex", "0.170.0"), ("pi", "1.8.0")]), ..Default::default() };
        let done = judge(&before, &asked, said.clone(), after);
        assert_eq!(done.moved, ["claude_code"]);
        assert_eq!(done.failed, [("codex".to_string(), "npm error EACCES".to_string())]);
        assert!(done.broken.is_empty());
        assert_eq!(done.summary(), "Claude Code 2.1.354, Codex failed: npm error EACCES");
        let lost = On { versions: versions(&[("claude_code", "2.1.354"), ("pi", "1.7.0")]), ..Default::default() };
        assert_eq!(judge(&before, &asked, said, lost).broken, ["codex", "pi"]);
    }

    /// A home with stub agents in it, and a script run there as a sandbox would.
    #[cfg(target_os = "linux")]
    struct Home(std::path::PathBuf);

    #[cfg(target_os = "linux")]
    impl Home {
        fn new() -> Home {
            let home = std::env::temp_dir().join(format!("dray-agents-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(home.join(".local/bin")).unwrap();
            Home(home)
        }

        fn stub(&self, path: &str, body: &str) -> std::path::PathBuf {
            use std::os::unix::fs::PermissionsExt;
            let at = self.0.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, format!("#!/bin/bash\n{body}\n")).unwrap();
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
            at
        }

        fn run(&self, script: &str, env: &[(&str, &str)]) -> (i32, String) {
            let out = std::process::Command::new("bash")
                .args(["-c", &script.replace("@DIRS@", AGENT_DIRS)])
                .env_clear()
                .env("HOME", &self.0)
                .env("PATH", "/usr/bin:/bin")
                .envs(env.iter().copied())
                .output()
                .unwrap();
            (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).trim().to_string())
        }

        fn left_over(&self) -> usize {
            std::fs::read_dir(self.0.join(".cache")).map_or(0, |d| d.count())
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn versions_are_read_off_what_is_installed() {
        let home = Home::new();
        home.stub(".local/bin/claude", "echo '2.1.300 (Claude Code)'");
        home.stub(".fx/bin/fx", "exit 1");
        std::fs::create_dir_all(home.0.join(".claude")).unwrap();
        std::fs::write(home.0.join(".claude/settings.json"), "{\n  \"autoUpdatesChannel\": \"stable\"\n}").unwrap();
        let (code, out) = home.run(VERSIONS_SH, &[("DRAY_BINS", "claude_code:claude fx:fx omp:no-such-agent")]);
        assert_eq!(code, 0);
        let read = read_lines(&out);
        assert_eq!(read.versions, versions(&[("claude_code", "2.1.300")]));
        assert_eq!(read.channels, versions(&[("claude_code", "stable")]));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_updater_moves_its_agent_and_says_why_when_it_cannot() {
        let home = Home::new();
        let bin = home.stub(".local/bin/fx", "[ \"$1\" = upgrade ] && { echo 'echo 0.0.19' > \"$0\"; echo done; exit 0; }\necho 0.0.18");
        assert_eq!(home.run(UPDATE_SH, &[("DRAY_BIN", "fx"), ("DRAY_ARGS", "upgrade")]), (0, "done".into()));
        assert!(std::fs::read_to_string(&bin).unwrap().contains("0.0.19"));
        home.stub(".local/bin/pi", "[ \"$1\" = update ] && { printf 'npm error EACCES\\n\\033[0m\\n'; exit 7; }\necho 1.8.0");
        assert_eq!(home.run(UPDATE_SH, &[("DRAY_BIN", "pi"), ("DRAY_ARGS", "update --self")]), (7, "npm error EACCES".into()));
        assert_eq!(home.run(UPDATE_SH, &[("DRAY_BIN", "nope"), ("DRAY_ARGS", "")]).0, 3);
        assert_eq!(home.left_over(), 0);
    }

    /// An npm agent whose updater left it half written runs again, its whole
    /// package put back, and the update reads failed.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_agent_its_updater_broke_is_put_back() {
        let home = Home::new();
        let cli = home.stub(
            ".local/lib/node_modules/@openai/codex/bin/codex.js",
            "d=$(dirname \"$(readlink -f \"$0\")\")/..\n[ \"$1\" = update ] && { rm \"$d/lib.txt\"; echo oops; exit 0; }\ncat \"$d/lib.txt\"",
        );
        std::fs::write(cli.parent().unwrap().parent().unwrap().join("lib.txt"), "codex-cli 0.170.0\n").unwrap();
        std::os::unix::fs::symlink("../lib/node_modules/@openai/codex/bin/codex.js", home.0.join(".local/bin/codex")).unwrap();
        let (code, said) = home.run(UPDATE_SH, &[("DRAY_BIN", "codex"), ("DRAY_ARGS", "update")]);
        assert_eq!((code, said.as_str()), (5, "stopped running after the update"));
        let (_, out) = home.run(VERSIONS_SH, &[("DRAY_BINS", "codex:codex")]);
        assert_eq!(read_lines(&out).versions, versions(&[("codex", "0.170.0")]));
        assert_eq!(home.left_over(), 0);
        // One whose link the updater dropped onto a file it never wrote.
        let old = home.stub(".local/share/claude/versions/1", "[ \"$1\" = update ] && { ln -sfn gone \"$HOME/.local/bin/claude\"; exit 1; }\necho 2.1.300");
        std::os::unix::fs::symlink(&old, home.0.join(".local/bin/claude")).unwrap();
        assert_eq!(home.run(UPDATE_SH, &[("DRAY_BIN", "claude"), ("DRAY_ARGS", "update")]).0, 1);
        let (_, out) = home.run(VERSIONS_SH, &[("DRAY_BINS", "claude_code:claude")]);
        assert_eq!(read_lines(&out).versions, versions(&[("claude_code", "2.1.300")]));
    }
}

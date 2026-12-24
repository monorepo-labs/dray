//! A Mac's login agent (`launchd.rs`): launchd runs the server and keeps it
//! through app quits and crashes. Same label, file and contents as the Tauri
//! app's, so whichever is installed owns the one job.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ui_base::dray_core::serve::SERVER_LOG;

const LABEL: &str = "com.yogesh.dray.server";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `Interactive`, since agents run builds under it and the default is throttled.
fn plist(exe: &str, log: &str, env: &[(&str, String)]) -> String {
    let (exe, log) = (escape(exe), escape(log));
    let pairs: String = env
        .iter()
        .map(|(k, v)| format!("<key>{k}</key><string>{}</string>", escape(v)))
        .collect();
    let env = if pairs.is_empty() {
        String::new()
    } else {
        format!("\n  <key>EnvironmentVariables</key><dict>{pairs}</dict>")
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{exe}</string><string>--serve</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ProcessType</key><string>Interactive</string>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>{env}
</dict>
</plist>
"#
    )
}

/// The `DRAY_HOME` a plist names, resolved: none, and one naming `~/.dray`,
/// are one home.
fn home_dir(plist: &str) -> Option<PathBuf> {
    let named = plist
        .split_once("<key>DRAY_HOME</key><string>")
        .and_then(|(_, rest)| rest.split_once("</string>"));
    let home = match named {
        Some((home, _)) => PathBuf::from(home),
        None => std::env::home_dir()?.join(".dray"),
    };
    Some(std::fs::canonicalize(&home).unwrap_or(home))
}

/// What to do about the job, given the one loaded and the file on disk.
#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    /// Unloading a job stops every turn under it, so one that only names
    /// another binary waits until its server has gone idle.
    Later,
    Now,
}

fn step(loaded: bool, on_disk: Option<&str>, wanted: &str) -> Step {
    match on_disk {
        Some(on_disk) if loaded && on_disk == wanted => Step::Nothing,
        // One on another home moves at once: the app could never reach it to ask.
        Some(on_disk) if loaded && home_dir(on_disk) == home_dir(wanted) => Step::Later,
        _ => Step::Now,
    }
}

/// The plist held back. Kept off the disk meanwhile, so the file always names
/// the loaded job and a quit before the reload loses nothing.
static PENDING: Mutex<Option<String>> = Mutex::new(None);

pub fn reload_pending() -> bool {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Loads the agent, or points it at this binary and environment.
pub fn ensure(binary: &Path, home: &Path, _alive: bool) -> Result<(), String> {
    let log = home.join(SERVER_LOG);
    let wanted = plist(&binary.to_string_lossy(), &log.to_string_lossy(), &crate::shared_env());
    let path = path()?;
    let loaded = launchctl(&["print", &target()])?.status.success();
    match step(loaded, std::fs::read_to_string(&path).ok().as_deref(), &wanted) {
        Step::Nothing => Ok(()),
        Step::Later => {
            *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(wanted);
            Ok(())
        }
        Step::Now => install(&path, &wanted, loaded),
    }
}

/// Loads what [`ensure`] held back, once the old server has gone.
pub fn reload_if_pending() -> Result<(), String> {
    let held = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
    held.map_or(Ok(()), |wanted| install(&path()?, &wanted, true))
}

fn install(path: &Path, wanted: &str, loaded: bool) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, wanted).map_err(|e| format!("{}: {e}", path.display()))?;
    if loaded {
        let _ = launchctl(&["bootout", &target()]);
    }
    let out = launchctl(&["bootstrap", &domain(), &path.to_string_lossy()])?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "launchctl bootstrap: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

/// Whether `pid` is this job's, so the app's own server.
pub fn is_app(pid: u32) -> bool {
    launchctl(&["print", &target()]).is_ok_and(|out| {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == format!("pid = {pid}"))
    })
}

fn path() -> Result<PathBuf, String> {
    let home = std::env::home_dir().ok_or("no home directory")?;
    Ok(home.join(format!("Library/LaunchAgents/{LABEL}.plist")))
}

fn domain() -> String {
    // SAFETY: no arguments, no failure mode.
    format!("gui/{}", unsafe { libc::getuid() })
}

fn target() -> String {
    format!("{}/{LABEL}", domain())
}

fn launchctl(args: &[&str]) -> Result<std::process::Output, String> {
    let run = std::process::Command::new("/bin/launchctl").args(args).output();
    run.map_err(|e| format!("could not run launchctl: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(exe: &str, home: &str) -> String {
        plist(exe, "/h/server.log", &[("DRAY_HOME", home.into())])
    }

    #[test]
    fn the_plist_runs_this_binary_as_the_server() {
        let text = plist(
            "/Applications/A & B.app/Contents/MacOS/dray",
            "/Users/me/.dray/server.log",
            &[],
        );
        assert!(
            text.contains("<string>/Applications/A &amp; B.app/Contents/MacOS/dray</string><string>--serve</string>")
        );
        assert!(text.contains("<key>KeepAlive</key><true/>"));
        assert!(text.contains(LABEL));
        assert!(!text.contains("DRAY_HOME"));
        let homed = plist(
            "/x/dray",
            "/h/server.log",
            &[("DRAY_HOME", "/h".into()), ("DRAY_NO_ANALYTICS", "1".into())],
        );
        assert!(homed.contains(
            "<dict><key>DRAY_HOME</key><string>/h</string><key>DRAY_NO_ANALYTICS</key><string>1</string></dict>"
        ));
        assert_eq!(home_dir(&homed), Some("/h".into()));
        assert_eq!(
            home_dir(&text),
            home_dir(&job(
                "/x/dray",
                &std::env::home_dir().unwrap().join(".dray").to_string_lossy()
            ))
        );
    }

    /// The Tauri app's own text for the same job, to the byte: a reader's
    /// loaded agent then needs no reload when the app under it is replaced.
    #[test]
    fn it_is_the_tauri_apps_own_plist() {
        let source = include_str!("../../../../desktop/src-tauri/src/launchd.rs");
        let (_, rest) = source.split_once("format!(\n        r#\"").unwrap();
        let (theirs, _) = rest.split_once("\"#").unwrap();
        let filled = theirs
            .replace("{label}", LABEL)
            .replace("{exe}", "/x/dray")
            .replace("{log}", "/h/server.log")
            .replace("{env}", "");
        assert_eq!(plist("/x/dray", "/h/server.log", &[]), filled);
    }

    #[test]
    fn a_running_job_is_left_until_it_is_idle() {
        let now = job("/new/dray", "/h");
        assert_eq!(step(true, Some(&now), &now), Step::Nothing);
        assert_eq!(step(true, Some(&job("/old/dray", "/h")), &now), Step::Later);
        assert_eq!(step(true, Some(&job("/old/dray", "/other")), &now), Step::Now);
        assert_eq!(
            step(false, Some(&now), &now),
            Step::Now,
            "booted out by Quit completely"
        );
        assert_eq!(step(false, None, &now), Step::Now);
    }
}

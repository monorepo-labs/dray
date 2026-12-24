//! Whether quitting asks first (`quit.rs`, `useQuitAtOnce.ts`).

use std::collections::BTreeSet;

use rune::Tx;
use serde_json::{Value, json};
use ui_base::{App, Reply};

use crate::host::host;

#[derive(Default)]
struct Quit {
    /// The question is on screen, unanswered.
    asked: bool,
    at_once: BTreeSet<&'static str>,
}

/// Something asked to quit. True holds the app open with the question up.
///
/// A second request while the first is unanswered goes through: with every way
/// out intercepted, a window that never painted would leave no way to quit.
pub fn requested(app: &mut App) -> bool {
    let quit = app.part_mut::<Quit>();
    let hold = !quit.asked && quit.at_once.is_empty();
    quit.asked |= hold;
    hold
}

/// Whether the question is on screen.
pub fn asking(app: &App) -> bool {
    app.part::<Quit>().is_some_and(|q| q.asked)
}

/// Any answer but quitting, so the next request asks again.
pub fn dismiss(app: &mut App) {
    app.part_mut::<Quit>().asked = false;
}

/// Quits, leaving the server and its sessions running unless `stop_sessions`.
pub fn confirm(app: &mut App, stop_sessions: bool, tx: &mut Tx) {
    dismiss(app);
    if !stop_sessions {
        return tx.quit();
    }
    let connected = app.connected();
    let args = json!({ "stopSessions": true });
    host(app, "confirm_quit", args, stop_server(connected), |_, reply, tx| {
        if let Err(e) = reply {
            log::warn!("could not stop the server: {}", ui_base::error_text(&e));
        }
        tx.quit();
    });
}

/// While `who` says so, a quit goes through unasked: onboarding and the sign-in
/// gate, where no session can be running and nothing would draw the question.
pub fn at_once(app: &mut App, who: &'static str, active: bool) {
    let quit = app.part_mut::<Quit>();
    if active {
        quit.at_once.insert(who);
    } else {
        quit.at_once.remove(who);
    }
}

/// Stops the server this app is attached to, and its agents with it.
async fn stop_server(connected: bool) -> Reply {
    use dray_core::store::{get_home_app_dir, home_override};
    let run = async |program: &str, args: &[&str]| {
        let done = tokio::process::Command::new(program).args(args).output().await;
        let done = done.map_err(|e| format!("{program}: {e}"))?;
        done.status
            .success()
            .then_some(Value::Null)
            .ok_or_else(|| Value::from(String::from_utf8_lossy(&done.stderr).trim()))
    };
    // launchd's job is the default home's; a home of its own runs a server as a child.
    if cfg!(target_os = "macos") && home_override().is_none() {
        let uid = tokio::process::Command::new("id").arg("-u").output().await;
        let uid = uid.map_err(|e| e.to_string())?.stdout;
        let job = format!("gui/{}/com.yogesh.dray.server", String::from_utf8_lossy(&uid).trim());
        return run("launchctl", &["bootout", &job]).await;
    }
    // `serve-port` outlives a server that died, and its pid may be another
    // program's by now, so only a server on the other end of the wire is stopped.
    if !connected {
        return Ok(Value::Null);
    }
    let home = get_home_app_dir().await.map_err(|e| format!("{e:#}"))?;
    let written = tokio::fs::read_to_string(home.join(dray_core::serve::PORT_FILE)).await;
    let written = written.map_err(|e| e.to_string())?;
    let pid = written.lines().nth(2).and_then(|l| l.trim().parse::<u32>().ok());
    let pid = pid.ok_or("no pid in serve-port")?.to_string();
    if cfg!(windows) {
        run("taskkill", &["/PID", &pid, "/T", "/F"]).await
    } else {
        run("kill", &["-TERM", &pid]).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_once_and_a_second_request_goes_through() {
        let mut app = App::bare();
        assert!(requested(&mut app));
        assert!(asking(&app));
        assert!(!requested(&mut app));
    }

    #[test]
    fn a_dismissed_question_is_asked_again() {
        let mut app = App::bare();
        requested(&mut app);
        dismiss(&mut app);
        assert!(!asking(&app));
        assert!(requested(&mut app));
    }

    #[test]
    fn a_screen_with_no_sessions_behind_it_quits_at_once() {
        let mut app = App::bare();
        at_once(&mut app, "onboarding", true);
        at_once(&mut app, "sign-in", true);
        at_once(&mut app, "sign-in", false);
        assert!(!requested(&mut app));
        assert!(!asking(&app));
        at_once(&mut app, "onboarding", false);
        assert!(requested(&mut app));
    }
}

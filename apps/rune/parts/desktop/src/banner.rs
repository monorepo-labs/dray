//! Desktop banners that click back into the session they came from
//! (`notifications.rs`).

use rune::{AppHandle, Tx};
use serde_json::{Value, json};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::{Action, App, Nav};

use crate::State;

/// How long a banner stays up, and so how long its click is waited on.
const BANNER_MS: u32 = 60_000;

/// What `notify_session` is given.
pub struct Banner {
    pub session: String,
    /// Picks the sound, which only a Mac's banner makes.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub kind: String,
    pub title: String,
    pub body: String,
}

/// Shows it, and answers once it is up. Best effort: the in-app notice and the
/// sidebar's rail both survive a banner that failed.
#[cfg(target_os = "linux")]
pub fn post(banner: Banner, app: AppHandle<App>) -> Result<(), String> {
    crate::rt().block_on(linux::notify(banner, app))
}

/// Waiting on the click blocks until the reader acts or the banner times out:
/// one parked thread a banner, bounded by that timeout.
#[cfg(not(target_os = "linux"))]
pub fn post(banner: Banner, app: AppHandle<App>) -> Result<(), String> {
    // `UNUserNotificationCenter` raises an uncaught exception in a process with
    // no bundle: an abort, not an error to return.
    #[cfg(target_os = "macos")]
    if !std::env::current_exe().is_ok_and(|exe| bundled(&exe)) {
        return Ok(());
    }
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        request_auth_once();

        let mut notification = notify_rust::Notification::new();
        notification
            .summary(&banner.title)
            .body(&banner.body)
            .auto_icon()
            .timeout(notify_rust::Timeout::Milliseconds(BANNER_MS));
        #[cfg(target_os = "macos")]
        notification.sound_name(sound_for(&banner.kind));
        // Toasts are filed under an app id, PowerShell's unless told. Only an
        // installed app has a shortcut that names its own.
        #[cfg(windows)]
        if !cfg!(debug_assertions) {
            notification.app_id(crate::APP_ID);
        }
        let handle = match notification.show() {
            Ok(handle) => handle,
            Err(e) => return log::warn!("could not post a banner: {e}"),
        };
        #[cfg(target_os = "macos")]
        handle.wait_for_action(|action| {
            // Only a tap on the body asks to look. A dismissal is `"__closed"`,
            // but the timeout's expiry is `""`.
            if action == "default" {
                activate(&app, banner.session.clone());
            }
        });
        #[cfg(windows)]
        let _ = (handle, &app, &banner.session);
    });
    Ok(())
}

/// Whether a binary runs from inside a `.app`.
#[cfg(any(target_os = "macos", test))]
fn bundled(exe: &std::path::Path) -> bool {
    let up = exe.ancestors().nth(3);
    up.is_some_and(|app| app.extension().is_some_and(|e| e == "app"))
        && exe.parent().is_some_and(|dir| dir.ends_with("Contents/MacOS"))
}

/// Brings the window forward and says which session was asked for. The system
/// raises the app on its own, but nothing about being in front selects one.
#[cfg(unix)]
fn activate(app: &AppHandle<App>, session: String) {
    app.open();
    app.update(move |app, tx| app.emit("notification_activated", json!(session), tx));
}

/// Opens what a banner was about. A hidden session draws its cards beside its
/// parent, so that opens in its place, or where it was adopted, if either is there.
pub fn activated(app: &mut App, id: &str, tx: &mut Tx) {
    let clicks = &mut app.part_mut::<State>().clicks;
    *clicks += 1;
    let from = (*clicks, app.nav.clone());
    let id = id.to_string();
    find(app, id.clone(), tx, move |app, item, tx| {
        let up = item
            .filter(|i| i.hidden)
            .and_then(|i| i.adopted_by.or(i.parent_session_id));
        let Some(up) = up else {
            return arrive(app, &from, id, tx);
        };
        find(app, up, tx, move |app, parent, tx| {
            arrive(app, &from, parent.map_or(id, |p| p.session_id), tx);
        });
    });
}

/// The reader's own move since the click wins, and so does a later click.
fn arrive(app: &mut App, from: &(u64, Nav), id: String, tx: &mut Tx) {
    if app.part_mut::<State>().clicks == from.0 && app.nav == from.1 {
        app.act(Action::Open(id), tx);
    }
}

/// A session's index entry, off the lists or from the server.
fn find(
    app: &mut App,
    id: String,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Option<SessionIndexItem>, &mut Tx) + Send + 'static,
) {
    if let Some(item) = app.store.session(&id).cloned() {
        return land(app, Some(item), tx);
    }
    app.call("session_index_item", json!({ "sessionId": id }), |app, reply, tx| {
        let item = reply.ok().and_then(|v: Value| serde_json::from_value(v).ok());
        land(app, item, tx);
    });
}

/// A banner with no name set is silent, and `""` is the system's default. A
/// question holds its session open, so it gets one that stands out.
#[cfg(any(target_os = "macos", test))]
fn sound_for(kind: &str) -> &'static str {
    match kind {
        "asking" => "Ping",
        _ => "",
    }
}

/// Asks the system for permission, once a process. The first call blocks until
/// the reader answers, so it must not be per banner.
#[cfg(target_os = "macos")]
fn request_auth_once() {
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        if let Err(e) = notify_rust::request_auth_blocking() {
            log::warn!("no permission for banners: {e}");
        }
    });
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{App, AppHandle, BANNER_MS, Banner};
    use futures::StreamExt;

    const BUS_NAME: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";

    /// Posts the banner and waits on its click over D-Bus, on a task.
    ///
    /// Not notify-rust's `wait_for_action`: that waits until the server
    /// reports the banner closed, and GNOME keeps an expired banner in its
    /// tray without saying so, so the wait would never end. This one ends at
    /// the banner's own timeout and takes the banner down with it, as the
    /// Mac's does, so a late click cannot land on nothing.
    ///
    /// Silent on purpose: the window plays the app's own clip beside it
    /// (`notify.ts`), where a server's default sound is one every app makes.
    pub async fn notify(banner: Banner, app: AppHandle<App>) -> Result<(), String> {
        let mut notification = notify_rust::Notification::new();
        match icon() {
            Some(path) => notification.icon(path),
            None => notification.auto_icon(),
        };
        notification
            .appname("Dray")
            .summary(&banner.title)
            .body(&banner.body)
            // The spec's key for a click on the body. GNOME, KDE and dunst
            // take it there; xfce draws it as a button, hence the label.
            .action("default", "Open")
            .hint(notify_rust::Hint::SuppressSound(true))
            .timeout(notify_rust::Timeout::Milliseconds(BANNER_MS));
        // Listening before posting, so no click can land between the two. A
        // failed listen still posts: the banner is worth showing unclickable.
        let signals = listen()
            .await
            .inspect_err(|e| log::warn!("could not listen for a banner's click: {e}"))
            .ok();
        let id = notification.show_async().await.map_err(|e| e.to_string())?.id();
        let Some(signals) = signals else { return Ok(()) };

        tokio::spawn(async move {
            let wait = std::time::Duration::from_millis(BANNER_MS.into());
            match tokio::time::timeout(wait, clicked(signals, id)).await {
                Ok(true) => super::activate(&app, banner.session),
                Ok(false) => {}
                Err(_) => close(id).await,
            }
        });
        Ok(())
    }

    /// Every signal the notification server sends, in order. One stream for
    /// both signals, never one each: a click is sent with the close right
    /// behind it, and two streams raced in a `select!` read the close first
    /// about half the time, losing the click.
    async fn listen() -> zbus::Result<zbus::proxy::SignalStream<'static>> {
        let conn = zbus::Connection::session().await?;
        let proxy = zbus::Proxy::new(&conn, BUS_NAME, PATH, BUS_NAME).await?;
        proxy.receive_all_signals().await
    }

    /// Whether banner `id` was clicked, answered once it is clicked or closed.
    async fn clicked(mut signals: zbus::proxy::SignalStream<'static>, id: u32) -> bool {
        while let Some(msg) = signals.next().await {
            let header = msg.header();
            match header.member().map(|m| m.as_str()) {
                Some("ActionInvoked") => {
                    if let Ok((nid, key)) = msg.body().deserialize::<(u32, String)>()
                        && nid == id
                    {
                        return key == "default";
                    }
                }
                Some("NotificationClosed")
                    if msg.body().deserialize::<(u32, u32)>().is_ok_and(|(nid, _)| nid == id) =>
                {
                    return false;
                }
                _ => {}
            }
        }
        false
    }

    /// The app's icon as a file, written once a process. A banner names its
    /// icon by theme name or path, and nothing installs Dray into an icon
    /// theme — an AppImage installs nothing at all — so the name drew a
    /// broken image.
    fn icon() -> Option<&'static str> {
        static ICON: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        ICON.get_or_init(|| {
            let (name, bytes): (_, &[u8]) = if cfg!(debug_assertions) {
                (
                    "icon-dev.png",
                    include_bytes!("../../../../desktop/src-tauri/icons/dev/128x128.png"),
                )
            } else {
                (
                    "icon.png",
                    include_bytes!("../../../../desktop/src-tauri/icons/128x128.png"),
                )
            };
            let cache = std::env::var_os("XDG_CACHE_HOME")
                .filter(|d| !d.is_empty())
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::home_dir().map(|h| h.join(".cache")))?;
            let path = cache.join("dray").join(name);
            std::fs::create_dir_all(path.parent()?).ok()?;
            std::fs::write(&path, bytes).ok()?;
            path.into_os_string().into_string().ok()
        })
        .as_deref()
    }

    async fn close(id: u32) {
        let Ok(conn) = zbus::Connection::session().await else {
            return;
        };
        let _ = conn
            .call_method(Some(BUS_NAME), PATH, Some(BUS_NAME), "CloseNotification", &(id,))
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Desktop;
    use ui_base::fixture;

    #[test]
    fn only_a_question_stands_out() {
        assert_eq!(sound_for("asking"), "Ping");
        assert_eq!(sound_for("completed"), "");
    }

    /// What a click on a banner for `id` opens.
    fn opens(app: &mut App, id: &str) -> Option<String> {
        app.emit("notification_activated", json!(id), &mut Tx::default());
        app.nav.session.clone()
    }

    fn world() -> App {
        let mut app = App::with_parts(&[&Desktop]);
        fixture::world(&mut app);
        app
    }

    fn child_of(app: &App, up: &str) -> SessionIndexItem {
        let mut child = app.store.sessions[0].clone();
        (child.session_id, child.hidden) = ("hidden-child".into(), true);
        (child.parent_session_id, child.adopted_by) = (Some(up.into()), None);
        child
    }

    #[test]
    fn a_click_opens_its_session() {
        let mut app = world();
        let id = app.store.sessions[0].session_id.clone();
        assert_eq!(opens(&mut app, &id), Some(id));
        assert_eq!(app.nav.page, ui_base::Page::Task);
    }

    #[test]
    fn a_hidden_session_opens_its_parent_or_where_it_was_adopted() {
        let mut app = world();
        let (up, adopter) = (
            app.store.sessions[0].session_id.clone(),
            app.store.sessions[1].session_id.clone(),
        );
        let child = child_of(&app, &up);
        app.store.sessions.push(child);
        assert_eq!(opens(&mut app, "hidden-child"), Some(up));

        app.store.sessions.last_mut().unwrap().adopted_by = Some(adopter.clone());
        assert_eq!(opens(&mut app, "hidden-child"), Some(adopter));

        app.store.sessions.last_mut().unwrap().adopted_by = Some("deleted".into());
        assert_eq!(
            opens(&mut app, "hidden-child"),
            Some("hidden-child".into()),
            "nowhere better to go"
        );
    }

    #[test]
    fn the_later_of_two_clicks_wins() {
        let mut app = world();
        let (first, second) = (
            app.store.sessions[0].session_id.clone(),
            app.store.sessions[1].session_id.clone(),
        );
        let nav = app.nav.clone();
        app.part_mut::<State>().clicks = 2;
        // The first one's lookup answers last.
        arrive(&mut app, &(1, nav.clone()), first, &mut Tx::default());
        assert_eq!(app.nav, nav);
        arrive(&mut app, &(2, nav), second.clone(), &mut Tx::default());
        assert_eq!(app.nav.session, Some(second));
    }

    #[test]
    fn only_a_binary_in_an_app_is_bundled() {
        let is = |path: &str| bundled(std::path::Path::new(path));
        assert!(is("/Applications/Dray.app/Contents/MacOS/dray-rune"));
        assert!(!is("/src/rune/target/release/dray-rune"));
        assert!(!is("/src/My.app/target/release/dray-rune"));
    }

    #[test]
    fn a_session_the_lists_lack_is_asked_for() {
        let mut app = world();
        let up = app.store.sessions[0].session_id.clone();
        let child = child_of(&app, &up);
        app.answers(&[("session_index_item", json!(child))]);
        assert_eq!(opens(&mut app, "hidden-child"), Some(up));
    }
}

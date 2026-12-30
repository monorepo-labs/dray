//! What only the operating system does: quitting, banners, the badge, links,
//! where the window was, and the commands this machine answers itself.

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::LazyLock;

use rune::{App as Host, AppHandle, Chord, KeyEvent, MenuItem, QuitReason, Tx, WindowHandle, WindowPointerEvent};
use serde::Serialize;
use serde_json::{Value, json};
use ui_base::dray_core::{self, apps};
use ui_base::servers::{LOCAL, SERVER_CONNECTED};
use ui_base::{Action, App, Part, Work};

#[cfg(target_os = "linux")]
pub mod appimage;
mod attention;
mod banner;
#[cfg(target_os = "linux")]
mod cover;
mod island;
mod place;
mod quit;
pub mod server;
mod viewing;

/// The one macOS, D-Bus and Windows' banners know this app by: the shipped
/// app's own, which it is installed over.
const APP_ID: &str = "com.yogesh.dray";

pub struct Desktop;

#[derive(Default)]
struct State {
    /// Set once the window's first frame is up.
    window: Rc<OnceCell<WindowHandle>>,
    quit_asked: bool,
    attention: usize,
    place: place::Placed,
    viewing: viewing::Viewing,
    /// The bots Dray Island was last told to keep quiet.
    hushed: Option<String>,
}

/// For the core's async functions, on whichever thread a command runs.
fn rt() -> &'static tokio::runtime::Runtime {
    static RT: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime starts")
    });
    &RT
}

/// First thing in `main`. False where Dray already runs: it has been brought
/// forward, and this copy is to exit.
///
/// A debug build skips that and the links with it: worktree builds run side by
/// side, and the scheme belongs to the release.
pub fn start() -> bool {
    #[cfg(target_os = "linux")]
    appimage::cloexec();
    dray_core::install_tls();
    if cfg!(debug_assertions) {
        return true;
    }
    rune::url_schemes(["dray"]);
    rune::single_instance(APP_ID)
}

/// The window came forward, or went behind another.
fn focused(app: &mut App, on: bool, tx: &mut Tx) {
    let facts = app.window.get();
    app.window.set(ui_base::WindowFacts { focused: on, ..facts });
    if on && cfg!(target_os = "linux") {
        attention::urgent(app, false);
    }
    if on {
        app.see_open();
    }
    viewing::report(app);
    app.emit("window_focused", json!(on), tx);
}

/// Every `dray://` link opens and focuses the app, and nothing reads its path.
/// Never log one: a phone's callback carries a one-time code.
fn linked(app: &mut App) {
    if let Some(handle) = app.handle() {
        handle.open();
    }
}

/// Rune's Mac menu has the rest of the React app's already.
fn menus(host: Host<App>) -> Host<App> {
    const ABOUT: &str = "orderFrontStandardAboutPanel:";
    let full = MenuItem::new("Toggle Full Screen", |_: &mut App, tx: &mut Tx| tx.toggle_full_screen());
    // Those naming one place keep the order they come in.
    host.menu_item(MenuItem::separator().after(ABOUT))
        .menu_item(
            MenuItem::new("Check for Updates…", |app: &mut App, tx: &mut Tx| {
                app.act(Action::CheckForUpdates, tx)
            })
            .id("check-update")
            .after(ABOUT),
        )
        .menu_item(match "ctrl+cmd+f".parse() {
            Ok(key) => full.menu("View").key_equivalent(key),
            Err(_) => full.menu("View"),
        })
        .menu_item(MenuItem::new("Zoom", |_: &mut App, tx: &mut Tx| tx.toggle_maximized()).menu("Window"))
}

impl Part for Desktop {
    fn id(&self) -> &'static str {
        "desktop"
    }

    fn quit(&self, app: &mut App) {
        place::save(app);
    }

    fn window(&self, host: Host<App>, app: &mut App) -> Host<App> {
        let window = app.part_mut::<State>().window.clone();
        #[cfg(target_os = "linux")]
        let covered = host.handle();
        let host = host
            .on_ready(move |handle| {
                #[cfg(target_os = "linux")]
                cover::watch(handle, covered.clone());
                let _ = window.set(handle.clone());
            })
            .on_quit_request_with_reason(|app, reason: QuitReason, tx| quit::asked(app, reason, tx))
            .on_open_url(|app, _, _| linked(app));
        let host = if cfg!(target_os = "macos") { menus(host) } else { host };
        #[cfg(target_os = "linux")]
        if !cfg!(debug_assertions) && appimage::running() {
            // Never installed, so it names itself the scheme's handler.
            appimage::forget_moved("dray");
            let claimed = host.handle().register_url_scheme("dray");
            std::thread::spawn(move || {
                if let Err(e) = rt().block_on(claimed) {
                    log::warn!("could not register dray://: {e}");
                }
            });
        }
        island::launch(app);
        viewing::watch(place::restore(host, app), app)
    }

    /// The window is the one it was, and nothing says these again.
    fn reloaded(&self, before: &mut App, app: &mut App) {
        let was = std::mem::take(before.part_mut::<State>());
        *app.part_mut::<State>() = State {
            window: was.window,
            attention: was.attention,
            place: was.place,
            ..State::default()
        };
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        attention::count(app);
        island::hush(app);
        viewing::show(app);
        false
    }

    fn pointer(&self, event: &WindowPointerEvent, handle: &AppHandle<App>) {
        viewing::pointed(event, handle);
    }

    fn focus(&self, on: bool, app: &mut App, tx: &mut Tx) {
        focused(app, on, tx);
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        let server = app.machines.from().to_string();
        if name == SERVER_CONNECTED && server != LOCAL {
            viewing::reconnected(app, &server);
        }
    }

    fn connected(&self, app: &mut App) {
        viewing::reconnected(app, LOCAL);
    }

    /// The React app's menu has no Close, so ⌘W never shuts its window. Rune's
    /// has, and takes the key where no part did.
    fn key(&self, key: &KeyEvent, _: &mut App, tx: &mut Tx) -> bool {
        cfg!(target_os = "macos") && Chord::parse("mod+w").is_ok_and(|close| close.matches_tx(key, tx))
    }

    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
        match cmd {
            "confirm_quit" => return Some(quit::confirm(args, app)),
            "dismiss_quit" => return Some(quit::dismiss(app)),
            _ => {}
        }
        // A snapshot or a test touches nothing of this machine's.
        let handle = app.handle()?;
        let text = |key: &str| args[key].as_str().unwrap_or_default().to_string();
        Some(match cmd {
            "notify_session" => {
                let banner = banner::Banner {
                    session: text("sessionId"),
                    kind: text("kind"),
                    title: text("title"),
                    body: text("body"),
                };
                work(move || banner::post(banner, handle))
            }
            "set_window_urgent" => {
                attention::urgent(app, args["urgent"] == true);
                work(|| Ok(()))
            }
            "set_app_selection" => {
                apps::set_app_selection(args["sessionId"].as_str().map(str::to_string));
                work(|| Ok(()))
            }
            "idle_seconds" => work(|| Ok(apps::idle_seconds())),
            "machine_name" => work(|| Ok(rt().block_on(apps::machine_name()))),
            "configure_island" => {
                let key = text("key");
                work(move || island::configure(key))
            }
            "island_running" => work(|| Ok(island::running())),
            "island_done" => {
                let note = args["note"].as_str().map(str::to_string);
                let (id, rows) = (text("sessionId"), args["rows"].clone());
                work(move || island::done(id, note, (!rows.is_null()).then_some(rows)))
            }
            "island_prefs" => work(|| Ok(island::prefs_and_key())),
            "set_island_pref" => {
                let (name, value) = (text("name"), text("value"));
                work(move || island::set_pref(name, value))
            }
            "island_voice_model" => work(|| Ok(rt().block_on(apps::island_voice_model()))),
            "download_island_voice_model" => work(|| rt().block_on(apps::download_island_voice_model())),
            "delete_island_voice_model" => work(island::delete_voice),
            _ => return None,
        })
    }
}

/// `run`'s answer as the wire's own.
fn work<T: Serialize>(run: impl FnOnce() -> Result<T, String> + Send + 'static) -> Work {
    Box::new(move || {
        let answer = run().map_err(Value::from)?;
        serde_json::to_value(answer).map_err(|e| Value::from(e.to_string()))
    })
}

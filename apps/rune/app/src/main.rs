//! Dray's desktop app on Rune: the window, over every part.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod backdrop;
mod emulator;
#[cfg(test)]
mod foot;
#[cfg(test)]
mod once;
mod parts;
#[cfg(test)]
mod switches;
#[cfg(test)]
mod world;

fn main() {
    // Ahead of the server's half: both say it to people and to servers.
    ui_base::dray_core::about::set("rune", ui_base::VERSION);
    // Unset, the home is `~/.dray`: this machine's real server, and maybe the
    // one running whoever built this.
    if cfg!(debug_assertions) && std::env::var_os("DRAY_HOME").is_none_or(|v| v.is_empty()) {
        eprintln!("a debug build needs DRAY_HOME: run ./scratch app");
        std::process::exit(1);
    }
    // Ahead of all that is the window's: a server has none.
    if part_server::asked() {
        part_server::run();
    }
    // Or each git and gh the app runs opens a console window of its own.
    #[cfg(windows)]
    ui_base::dray_core::platform::hidden_console();
    // It sets a variable, so before anything starts a thread.
    #[cfg(target_os = "linux")]
    ui_dictation::engine::audio::adopt_pulse_server();
    if !part_desktop::start() {
        return;
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,ui_=info,part_=info")).init();
    ui_base::run_with(parts::PARTS, |prefs| {
        ui_carry::over(prefs);
        part_updater::settle_channel(prefs);
    });
}

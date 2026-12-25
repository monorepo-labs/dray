//! Dray's desktop app on Rune: the window, over every part.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod emulator;

use ui_base::Part;

/// Every part, one line each. Where two answer the same place the first wins,
/// so what decides for a case (a bot's chat) sits above what draws the rest.
/// Pages that take the whole window stack the other way: the last is on top.
static PARTS: &[&dyn Part] = &[
    // Before the rest, so a panic while one of them starts up is reported.
    &part_telemetry::Telemetry,
    // Before Settings: a recording holds the microphone open, so it has the first
    // claim on Escape, and takes it only then.
    &part_dictation::Dictation,
    // Then: Escape shuts Settings before anything under it hears one.
    &part_settings::Settings,
    &ui_issues::IssueData,
    &ui_pictures::PictureViewer,
    &ui_markdown::TableMenu,
    // Ahead of `PrData`: a turn's end is stamped before the read it sets off, or
    // that read looks older than the turn and posts no merge card.
    &part_bot_cards::BotCards,
    &ui_prs::PrData,
    &ui_vault::Vaults,
    &part_shell::Shell,
    // Ahead of `Tabs`: it keeps ⌘T from the row while there is no engine.
    &part_browser::Browser,
    &part_tabs::Tabs,
    &part_splits::Splits,
    &part_sidebar::Sidebar,
    &part_terminal::Terminal,
    &emulator::Emulator,
    &part_new_task::NewTask,
    &part_attach_project::AttachProject,
    &part_bot_chat::BotChat,
    &part_transcript::Transcript,
    &part_secrets::Secrets,
    &part_media::Media,
    &part_tools::Tools,
    &part_cards::Cards,
    // Before the composer, whose Escape takes a queued prompt back once no menu is open.
    &part_mentions::Mentions,
    &part_composer::Composer,
    &part_attachments::Attachments,
    &part_pickers::Pickers,
    &part_bot_tasks::BotTasks,
    // Subtasks stand over a notice, which is the composer's own.
    &part_bot_waiting::BotWaiting,
    &part_composer_notices::ComposerNotices,
    &part_handoff::Handoff,
    &part_right_panel::RightPanel,
    &part_bot_panel::BotPanel,
    &part_runs::Runs,
    &part_changes::Changes,
    // Docs first: it holds a tab open while its edits are unsaved.
    &part_docs::Docs,
    &part_files::Files,
    &part_pulls::Pulls,
    &part_pr_panel::PrPanel,
    &part_issues::Issues,
    &part_issue_panel::IssuePanel,
    &part_browser_control::BrowserControl,
    &part_bots::Bots,
    &part_settings_spaces::SettingsSpaces,
    &part_settings_extras::SettingsExtras,
    &part_dictation_settings::DictationSettings,
    &part_accounts::Accounts,
    &part_assistants::Assistants,
    &part_vault_settings::VaultSettings,
    &part_servers::Servers,
    &part_add_server::AddServer,
    &part_tracker_settings::TrackerSettings,
    &part_sandbox_bases::SandboxBases,
    &part_sandboxes::Sandboxes,
    &part_cloud_bots::CloudBots,
    &part_plugin_market::PluginMarket,
    &part_updates::Updates,
    &part_updater::SelfUpdate,
    &part_holiday::Holiday,
    // The last page is on top: setup, then the gate, then the bot's pages.
    &part_first_run::FirstRun,
    &part_sign_in::SignIn,
    &part_onboarding::Onboarding,
    &part_notices::Notices,
    &part_desktop::Desktop,
    &part_server::Server,
    // Last, so a break covers whatever is open, bar the quit question.
    &part_breaks::Breaks,
    &part_updates::QuitQuestion,
];

fn main() {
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
    ui_base::run_with(PARTS, |prefs| {
        ui_carry::over(prefs);
        part_updater::settle_channel(prefs);
    });
}

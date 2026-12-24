//! The Open in button, and the list of installed apps behind it.
//!
//! Finding and starting apps is the core's own Rust, run in this process: the
//! apps are on the reader's machine, which the server need not be. A screen
//! draws [`open_in_button`]; a file link calls [`open_file`]; Settings' "Open
//! files with" row reads [`apps`], [`file_opener_choices`] and [`pick_file_opener`].

mod apps;
mod button;
mod launch;
mod opener;
#[cfg(test)]
mod tests;

pub use apps::{ExternalApp, Kind, app_icon, apps, load, refresh};
pub use button::open_in_button;
pub use launch::open_file;
pub use opener::{
    DIR_OPENER, FILE_OPENER, OPEN_DIR_KEY, OPEN_FILE_KEY, Opener, RUN_IN_KEY, TERMINAL_OPENER, file_opener_choices,
    line_url, pick_file_opener,
};

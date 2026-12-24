//! What several screens share about releases: the updater's state, the
//! changelog feed, a server too old for what was asked of it, the quit question
//! and the star prompt. `parts/updates` draws most of it; Settings, the pull
//! request panel and the sign-in gate read or drive the rest.

pub mod changelog;
mod host;
pub mod marks;
pub mod quit;
pub mod server_update;
pub mod star;
pub mod updater;

pub use host::{after, run_async};

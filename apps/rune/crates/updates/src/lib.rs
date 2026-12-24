//! What several screens share about releases: the updater's state, the changelog
//! feed, servers behind on theirs and the star prompt. `parts/updates` draws most
//! of it; Settings and the pull request panel read or drive the rest.

pub mod changelog;
mod host;
pub mod marks;
pub mod server_update;
pub mod star;
pub mod updater;

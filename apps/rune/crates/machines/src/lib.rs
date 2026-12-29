//! More than one server at once: This Mac's, and every remote over SSH, a
//! token or a relay. Which one a path, a session and a call belong to, what
//! each said last, and what waits for one that is down.
//!
//! The connections are the core's own (`dray_core::servers`), the code the
//! React app runs. [`Net`] holds them; everything else is state the app keeps
//! in one [`Machines`] and changes through its [`Host`]. Nothing here draws.

mod asked;
pub mod fixture;
pub mod flags;
pub mod held;
mod host;
pub mod kept;
pub mod links;
mod net;
pub mod orgs;
pub mod servers;
#[cfg(test)]
mod testing;
mod watches;

pub use dray_core::servers::{BoatPhase, BoatStatus, LOCAL, ServerInfo, ServerKind, ServerStatus};
pub use dray_core::ssh::{Fix, Stage};
pub use host::{Host, MACHINES_READ, Machines, SERVER_CONNECTED, heard, local_up, start};
pub use net::{Failure, Net};
pub use watches::watch_docs;

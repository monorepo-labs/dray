//! How a public Dray service gets and keeps its own certificate: ACME over
//! HTTP-01, answered on its own port 80, so TLS ends in the service and in
//! no company's edge. Used by the relay (apps/relay), which also has its
//! servers' certificates signed this way, and by the MCP service (apps/mcp).

mod acme;
mod counts;
pub mod log;
mod own;
mod plain;

pub use acme::{cas, write_private, Acme, CaSettings, Challenges};
pub use counts::{ip_key, Counts, Held};
pub use own::{keep, Slot};
pub use plain::{listen, read_head};
pub use rcgen::CertificateSigningRequest;

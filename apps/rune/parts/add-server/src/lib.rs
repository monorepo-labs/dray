//! Adding a server: address, host key, setting one up, Tailscale.
//!
//! A stand-in. PARTS.md, "add-server", says what goes here.

use ui_base::Part;

pub struct AddServer;

impl Part for AddServer {
    fn id(&self) -> &'static str {
        "add-server"
    }
}

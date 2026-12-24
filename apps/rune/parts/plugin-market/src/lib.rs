//! The marketplace for sandbox and tracker plugins.
//!
//! A stand-in. PARTS.md, "plugin-market", says what goes here.

use ui_base::Part;

pub struct PluginMarket;

impl Part for PluginMarket {
    fn id(&self) -> &'static str {
        "plugin-market"
    }
}

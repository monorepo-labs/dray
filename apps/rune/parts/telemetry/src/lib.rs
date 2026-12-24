//! Analytics and error reports.
//!
//! A stand-in. PARTS.md, "telemetry", says what goes here.

use ui_base::Part;

pub struct Telemetry;

impl Part for Telemetry {
    fn id(&self) -> &'static str {
        "telemetry"
    }
}

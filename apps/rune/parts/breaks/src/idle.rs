//! Seconds since the last key or pointer input anywhere on this desktop, or
//! `None` where the system cannot say: Windows, or Linux without an X display
//! or libXss.

/// The reader's idle time.
pub(crate) fn seconds() -> Option<f64> {
    #[cfg(target_os = "linux")]
    return x11::seconds();
    #[cfg(not(target_os = "linux"))]
    dray_core::apps::idle_seconds()
}

#[cfg(target_os = "linux")]
#[path = "x11_idle.rs"]
mod x11;

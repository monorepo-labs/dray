//! What differs by the machine the app runs on (`lib/platform.ts`).

use chrono::{DateTime, Local, TimeZone};

pub const MAC: bool = cfg!(target_os = "macos");
pub const LINUX: bool = cfg!(target_os = "linux");
pub const WINDOWS: bool = cfg!(target_os = "windows");

/// The device this app names to the agent with each prompt, as `send_msg`'s
/// `device`: the reader's own, whichever machine runs the agent.
pub const DEVICE: Option<&str> = if MAC {
    Some("mac")
} else if WINDOWS {
    Some("windows")
} else if LINUX {
    Some("linux")
} else {
    None
};

/// What copy calls the machine the app runs on.
pub const MACHINE: &str = if MAC { "Mac" } else { "machine" };

/// Whether a browser page can be split out beside the chat. On Linux every tab
/// lives in one X11 frame, so a page stays in the main view.
pub const SPLITS_PAGES: bool = MAC || WINDOWS;

/// This machine's wall clock with its UTC offset, as `send_msg`'s `sentAt`: a
/// bot is told the reader's own time, not its server's.
pub fn local_now() -> String {
    stamp(Local::now())
}

fn stamp<Z: TimeZone<Offset: std::fmt::Display>>(at: DateTime<Z>) -> String {
    at.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// A click or key with ⌘ held, or Ctrl off a Mac.
pub fn is_mod_click(held: rune::Mods) -> bool {
    let held = crate::Mods::of(held);
    held.meta || (!MAC && held.ctrl)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server parses it as RFC 3339, so seconds and a signed offset are required.
    #[test]
    fn local_now_is_the_wall_clock_with_its_offset() {
        let at = Local.with_ymd_and_hms(2026, 11, 24, 9, 5, 0).unwrap();
        let sent = stamp(at);
        assert!(sent.starts_with("2026-11-24T09:05:00"), "{sent}");
        let offset = &sent[19..];
        assert!(offset.len() == 6 && matches!(&offset[..1], "+" | "-"), "{sent}");
        assert_eq!(DateTime::parse_from_rfc3339(&sent).unwrap(), at);

        let west = chrono::FixedOffset::west_opt(3 * 3600 + 1800).unwrap();
        let at = west.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        assert_eq!(stamp(at), "2026-01-02T03:04:05-03:30");
    }
}

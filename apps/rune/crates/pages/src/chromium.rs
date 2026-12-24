//! Where Chromium's download stands, and the sentences for it. React's `lib/chromium.ts`.

use browser_pane::{EngineStatus, Fault};

/// The status Settings and the browser pane draw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Chromium {
    #[default]
    Absent,
    /// `total` is 0 until the server says how much there is.
    Downloading {
        received: u64,
        total: u64,
    },
    Extracting,
    Ready {
        version: String,
        size_bytes: u64,
    },
    Failed {
        message: String,
    },
}

/// The download's progress, 0 to 100, floored so a bar never reads done early.
pub fn chromium_percent(status: &Chromium) -> u8 {
    match *status {
        Chromium::Downloading { received, total } if total > 0 => (received * 100 / total).min(100) as u8,
        _ => 0,
    }
}

/// One sentence for the status, as the settings row and the pane say it.
pub fn describe_chromium(status: &Chromium) -> String {
    match status {
        Chromium::Downloading { .. } => {
            format!("Downloading Chromium for the browser… {}%", chromium_percent(status))
        }
        Chromium::Extracting => "Unpacking Chromium…".into(),
        Chromium::Ready { version, size_bytes } => {
            format!("Chromium {version}, {} on disk.", format_bytes(*size_bytes))
        }
        Chromium::Failed { message } => format!("Chromium could not be downloaded: {message}"),
        Chromium::Absent => "Chromium isn't downloaded, so the browser is off.".into(),
    }
}

/// Whether something is already on its way, so a button to start it would do nothing.
pub fn chromium_busy(status: &Chromium) -> bool {
    matches!(status, Chromium::Downloading { .. } | Chromium::Extracting)
}

/// React's `formatBytes`.
fn format_bytes(n: u64) -> String {
    let (unit, name) = match n {
        0..1_000 => return format!("{n} B"),
        1_000..1_000_000 => (1_000.0, "KB"),
        _ => (1_000_000.0, "MB"),
    };
    let value = n as f64 / unit;
    // `toFixed` takes an exact half up, where Rust takes it to the even digit.
    let half = (value * 4.0) % 2.0 == 1.0;
    let text = format!("{:.1}", if half { value + 0.01 } else { value });
    format!("{} {name}", text.strip_suffix(".0").unwrap_or(&text))
}

/// The engine's own status as Chromium's. `installed` is the version and size on disk. An engine
/// that broke while running is still a Chromium that's there: that trouble is [`broken`]'s.
pub(crate) fn from_engine(status: &EngineStatus, installed: Option<&(String, u64)>) -> Chromium {
    match status {
        EngineStatus::Downloading {
            downloaded_bytes,
            total_bytes,
        } => Chromium::Downloading {
            received: *downloaded_bytes,
            total: total_bytes.unwrap_or(0),
        },
        EngineStatus::Verifying => Chromium::Extracting,
        EngineStatus::Failed(f) if !ran(&f.fault) => Chromium::Failed {
            message: f.fault.to_string(),
        },
        _ => match installed {
            Some((version, size)) => Chromium::Ready {
                version: version.clone(),
                size_bytes: *size,
            },
            None => Chromium::Absent,
        },
    }
}

/// Why an installed engine isn't running, or None where it is or was never asked to.
pub(crate) fn broken(status: &EngineStatus) -> Option<String> {
    match status {
        EngineStatus::Failed(f) if ran(&f.fault) => Some(f.fault.to_string()),
        _ => None,
    }
}

/// Whether a fault is the engine's own, rather than its download's.
fn ran(fault: &Fault) -> bool {
    fault.is_transient() || matches!(fault, Fault::Launch(_) | Fault::Prevented(_) | Fault::Damaged(_))
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_pane::Failure;

    fn ready(size_bytes: u64) -> Chromium {
        Chromium::Ready {
            version: "151.3.24".into(),
            size_bytes,
        }
    }

    // `chromium.test.ts`, case for case.

    #[test]
    fn percent_is_floored_so_a_bar_never_reads_100_early() {
        assert_eq!(
            chromium_percent(&Chromium::Downloading {
                received: 999,
                total: 1000
            }),
            99
        );
    }

    #[test]
    fn percent_is_0_before_the_server_says_how_much_there_is() {
        assert_eq!(chromium_percent(&Chromium::Downloading { received: 0, total: 0 }), 0);
    }

    #[test]
    fn percent_is_0_for_every_state_that_is_not_a_download() {
        assert_eq!(chromium_percent(&Chromium::Extracting), 0);
    }

    #[test]
    fn names_the_progress_while_downloading() {
        assert_eq!(
            describe_chromium(&Chromium::Downloading {
                received: 50,
                total: 200
            }),
            "Downloading Chromium for the browser… 25%"
        );
    }

    #[test]
    fn carries_the_version_and_the_size_when_ready() {
        assert_eq!(
            describe_chromium(&ready(327_000_000)),
            "Chromium 151.3.24, 327 MB on disk."
        );
    }

    #[test]
    fn passes_the_reason_through_when_it_failed() {
        assert_eq!(
            describe_chromium(&Chromium::Failed {
                message: "no route to host".into()
            }),
            "Chromium could not be downloaded: no route to host"
        );
    }

    #[test]
    fn busy_covers_both_halves_of_an_install_and_nothing_else() {
        assert!(chromium_busy(&Chromium::Downloading { received: 0, total: 0 }));
        assert!(chromium_busy(&Chromium::Extracting));
        assert!(!chromium_busy(&Chromium::Absent));
        assert!(!chromium_busy(&Chromium::Failed { message: String::new() }));
    }

    // Ours.

    #[test]
    fn sizes_read_as_reacts_do() {
        for (n, text) in [
            (0, "0 B"),
            (999, "999 B"),
            (1_000, "1 KB"),
            (1_250, "1.3 KB"),
            (1_750, "1.8 KB"),
            (1_450, "1.4 KB"),
            (999_999, "1000 KB"),
            (2_300_000, "2.3 MB"),
            (376_812_544, "376.8 MB"),
        ] {
            assert_eq!(format_bytes(n), text, "{n}");
        }
    }

    #[test]
    fn a_download_that_failed_and_an_engine_that_broke_are_told_apart() {
        let failed = |fault| EngineStatus::Failed(Failure { fault, retry_at: None });
        let disk = ("158.0.7".to_string(), 5);

        let refused = failed(Fault::Server {
            host: "example.com".into(),
            status: 500,
        });
        assert_eq!(
            from_engine(&refused, None),
            Chromium::Failed {
                message: "example.com answered HTTP 500".into()
            }
        );
        assert_eq!(broken(&refused), None);

        let hung = failed(Fault::Hung);
        assert_eq!(
            from_engine(&hung, Some(&disk)),
            Chromium::Ready {
                version: "158.0.7".into(),
                size_bytes: 5
            }
        );
        assert_eq!(broken(&hung).as_deref(), Some("the engine isn't responding"));
    }

    #[test]
    fn a_download_without_a_length_is_one_at_0() {
        let status = from_engine(
            &EngineStatus::Downloading {
                downloaded_bytes: 7,
                total_bytes: None,
            },
            None,
        );
        assert_eq!(status, Chromium::Downloading { received: 7, total: 0 });
        assert_eq!(chromium_percent(&status), 0);
    }

    #[test]
    fn an_engine_on_disk_is_ready_before_it_runs() {
        let disk = ("158.0.7".to_string(), 5);
        for status in [
            EngineStatus::Unchecked,
            EngineStatus::Installed,
            EngineStatus::Connecting,
            EngineStatus::Ready,
        ] {
            assert!(matches!(from_engine(&status, Some(&disk)), Chromium::Ready { .. }));
            assert_eq!(from_engine(&status, None), Chromium::Absent);
        }
    }
}

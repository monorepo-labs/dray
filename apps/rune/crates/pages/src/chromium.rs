//! Where the engine's download stands, as the app draws it.

use browser_pane::{EngineStatus, Fault};
use ui_base::Chromium;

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
        assert_eq!(status.percent(), 0);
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

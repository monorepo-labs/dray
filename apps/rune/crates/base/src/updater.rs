use serde::Deserialize;

/// This build's own version: what an update is compared with, and what Settings
/// says. Apart from the Tauri app's, whose next stable release must never sort
/// above it and pull a Beta reader back.
pub const VERSION: &str = include_str!("../../../VERSION").trim_ascii();

/// What `update_status` says. Nothing is said until there is an update.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateStatus {
    /// `percent` is `None` where the download names no length.
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    Ready {
        version: String,
        notes: Option<String>,
    },
}

/// How a check or an install the reader asked for is going (`useUpdater.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ManualCheck {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Failed,
    InstallFailed,
    RelaunchFailed,
}

impl ManualCheck {
    /// The sentence a failed install has to say. The two name different cures.
    pub const fn failure(self) -> Option<&'static str> {
        match self {
            ManualCheck::InstallFailed => Some("Couldn't install the update."),
            ManualCheck::RelaunchFailed => Some("Update installed. Quit and open Dray again."),
            _ => None,
        }
    }
}

/// The updater's state. The `updates` part moves it; the sidebar's row and
/// Settings both draw it, from `app.part::<Updater>()`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Updater {
    pub status: Option<UpdateStatus>,
    pub manual: ManualCheck,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_status_reads_as_the_app_sends_it() {
        let read = |v| serde_json::from_value::<UpdateStatus>(v).ok();
        assert_eq!(
            read(json!({ "state": "downloading", "version": "0.53.0", "percent": null })),
            Some(UpdateStatus::Downloading {
                version: "0.53.0".into(),
                percent: None
            })
        );
        assert_eq!(
            read(json!({ "state": "ready", "version": "0.53.0", "notes": null })),
            Some(UpdateStatus::Ready {
                version: "0.53.0".into(),
                notes: None
            })
        );
    }

    #[test]
    fn only_a_failed_install_has_a_sentence() {
        assert_eq!(
            ManualCheck::InstallFailed.failure(),
            Some("Couldn't install the update.")
        );
        assert_eq!(
            ManualCheck::RelaunchFailed.failure(),
            Some("Update installed. Quit and open Dray again.")
        );
        for quiet in [
            ManualCheck::Idle,
            ManualCheck::Checking,
            ManualCheck::UpToDate,
            ManualCheck::Failed,
        ] {
            assert_eq!(quiet.failure(), None);
        }
    }
}

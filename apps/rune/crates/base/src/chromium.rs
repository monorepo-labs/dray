//! The browser's Chromium, which is downloaded after install (`chromium.ts`).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::App;

/// What is known of the engine behind the browser. The `browser` part moves it;
/// Settings draws it too.
#[derive(Default)]
pub struct Engine {
    /// `None` until read, and for good in a build with no engine.
    pub chromium: Option<Chromium>,
    /// Moves with each event, so an older read never undoes one.
    told: u32,
}

impl Engine {
    /// Where Chromium stands.
    pub fn chromium(app: &App) -> Option<&Chromium> {
        app.part::<Engine>()?.chromium.as_ref()
    }

    /// Whether this build has an engine at all. Without one there is nothing to
    /// open a page with, so no way in is offered.
    pub fn here(app: &App) -> bool {
        Engine::chromium(app).is_some()
    }

    /// Reads the status. A build with no engine refuses, which leaves it unread;
    /// a read lost to a dropped link says nothing about an engine already heard of.
    pub fn ask(app: &mut App) {
        let seen = app.part_mut::<Engine>().told;
        app.call("chromium_status", json!({}), move |app, reply, _| {
            let engine = app.part_mut::<Engine>();
            if engine.told == seen
                && let Ok(reply) = reply
            {
                engine.chromium = Chromium::read(&reply);
            }
        });
    }

    /// Takes a `chromium_status` event.
    pub fn told(app: &mut App, payload: &Value) {
        let engine = app.part_mut::<Engine>();
        engine.told += 1;
        engine.chromium = Chromium::read(payload);
    }
}

/// `chromium.rs`'s status, spelled again since the core has it only with its desktop half.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Chromium {
    Absent,
    Downloading {
        received: u64,
        total: u64,
    },
    Extracting,
    #[serde(rename_all = "camelCase")]
    Ready {
        version: String,
        size_bytes: u64,
    },
    Failed {
        message: String,
    },
}

impl Chromium {
    /// The status an event or a reply carries.
    pub fn read(payload: &Value) -> Option<Chromium> {
        Chromium::deserialize(payload)
            .inspect_err(|e| log::warn!("chromium status: {e}"))
            .ok()
    }

    /// How far along a download is, 0 to 100. Floored, so it never reads done early.
    pub fn percent(&self) -> u64 {
        match *self {
            Chromium::Downloading { received, total } if total > 0 => received * 100 / total,
            _ => 0,
        }
    }

    /// Nothing to press, only to wait for.
    pub fn busy(&self) -> bool {
        matches!(self, Chromium::Downloading { .. } | Chromium::Extracting)
    }

    /// One sentence for where it stands.
    pub fn describe(&self) -> String {
        match self {
            Chromium::Downloading { .. } => format!("Downloading Chromium for the browser… {}%", self.percent()),
            Chromium::Extracting => "Unpacking Chromium…".into(),
            Chromium::Ready { version, size_bytes } => format!("Chromium {version}, {} on disk.", bytes(*size_bytes)),
            Chromium::Failed { message } => format!("Chromium could not be downloaded: {message}"),
            Chromium::Absent => "Chromium isn't downloaded, so the browser is off.".into(),
        }
    }
}

/// `format.ts`'s `formatBytes`: decimal units, one place, no trailing `.0`.
fn bytes(n: u64) -> String {
    let short = |unit: f64| {
        let n = n as f64 / unit;
        // `toFixed` takes an exact half up, where Rust takes it to the even digit.
        let half = (n * 4.0) % 2.0 == 1.0;
        let n = format!("{:.1}", if half { n + 0.01 } else { n });
        n.strip_suffix(".0").map(str::to_owned).unwrap_or(n)
    };
    match n {
        0..1_000 => format!("{n} B"),
        1_000..1_000_000 => format!("{} KB", short(1e3)),
        _ => format!("{} MB", short(1e6)),
    }
}

/// `chromium.test.ts`.
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn at(received: u64, total: u64) -> Chromium {
        Chromium::Downloading { received, total }
    }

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
            assert_eq!(bytes(n), text, "{n}");
        }
    }

    fn failed(message: &str) -> Chromium {
        Chromium::Failed {
            message: message.into(),
        }
    }

    #[test]
    fn a_percentage_floors_so_it_never_reads_done_before_the_last_byte() {
        assert_eq!(at(999, 1000).percent(), 99);
    }

    #[test]
    fn a_percentage_is_zero_for_anything_but_a_download_and_for_an_empty_total() {
        assert_eq!(at(0, 0).percent(), 0);
        assert_eq!(Chromium::Extracting.percent(), 0);
    }

    #[test]
    fn only_what_is_on_its_way_is_busy() {
        assert!(at(1, 2).busy() && Chromium::Extracting.busy());
        assert!(!Chromium::Absent.busy() && !failed("no").busy());
    }

    #[test]
    fn a_download_carries_its_percentage() {
        assert_eq!(at(50, 200).describe(), "Downloading Chromium for the browser… 25%");
    }

    #[test]
    fn ready_names_version_and_size() {
        let ready = json!({ "state": "ready", "version": "151.3.24", "sizeBytes": 327_000_000 });
        let ready = Chromium::read(&ready).expect("reads");
        assert_eq!(ready.describe(), "Chromium 151.3.24, 327 MB on disk.");
    }

    #[test]
    fn a_failure_repeats_the_backends_own_words() {
        assert_eq!(
            failed("no route to host").describe(),
            "Chromium could not be downloaded: no route to host"
        );
    }

    #[test]
    fn an_answer_an_event_overtook_is_dropped() {
        let mut app = App::bare();
        assert!(!Engine::here(&app));
        app.answers(&[("chromium_status", json!({ "state": "absent" }))]);
        Engine::ask(&mut app);
        assert_eq!(Engine::chromium(&app), Some(&Chromium::Absent));
        Engine::told(&mut app, &json!({ "state": "extracting" }));
        assert_eq!(Engine::chromium(&app), Some(&Chromium::Extracting));
    }

    #[test]
    fn a_failed_read_forgets_no_engine() {
        let mut app = App::bare();
        app.answers(&[]);
        Engine::ask(&mut app);
        assert!(!Engine::here(&app), "refused, as by a build with none");
        Engine::told(&mut app, &json!({ "state": "absent" }));
        Engine::ask(&mut app);
        assert!(Engine::here(&app));
    }

    #[test]
    fn a_size_drops_a_trailing_zero() {
        assert_eq!(bytes(999), "999 B");
        assert_eq!(bytes(1_500), "1.5 KB");
        assert_eq!(bytes(327_400_000), "327.4 MB");
    }
}

use std::cmp::Ordering;

use crate::{Cloud, Error, LOCAL, Server};

/// The CLI release each newer server feature first shipped in. A server's
/// welcome says its release, so the app can ask for an update before the reader
/// meets `unknown command`.
pub mod since {
    /// Agent sign-ins run on the server, and moving a bot between servers.
    pub const SIGN_IN: &str = "0.23.0";
    pub const MOVE_BOT: &str = "0.23.0";
    /// Boat keys, sign-ins and bases; and a project's bot tasks on a machine (#1861).
    pub const BOAT: &str = "0.24.0";
    pub const BOT_TASKS: &str = "0.24.0";
    /// A server's Boat task machines relayed to the app that asked for one (#1957).
    pub const BOAT_RELAY: &str = "0.27.0";
    /// Update Dray and weekly rebuilds on Boat bases (#1959).
    pub const BOAT_UPKEEP: &str = "0.27.0";
    /// A warm agent on a Boat task machine, for a task taking its checkout in place.
    pub const BOAT_WARM: &str = "0.28.0";
    /// Instabox, Agent37 and E2B beside Boat: every `boat_*` call takes a
    /// `provider`, which an older server ignores and acts on Boat instead.
    /// cli-v0.29.0 shipped before this, so the next release is the first.
    pub const SANDBOXES: &str = "0.30.0";
    /// Several accounts on one provider: `sandbox_accounts`, and an account id
    /// in `provider`, which an older server refuses as no provider.
    pub const SANDBOX_ACCOUNTS: &str = "0.30.2";
    /// omp signed in on a Cloud machine or a Boat sandbox. cli-v0.34.0 was
    /// tagged before the omp harness landed, so the next release is the first.
    pub const OMP: &str = "0.35.0";
    /// A server updating its own agents and its sandbox bases' (#2378).
    /// cli-v0.35.3 shipped without it, so the next release is the first.
    pub const AGENT_UPKEEP: &str = "0.35.4";
}

/// Semver order, prerelease below its release (`0.27.0-beta.1` < `0.27.0`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let halves = |v: &str| match v.split_once('-') {
        Some((core, pre)) => (core.to_string(), pre.to_string()),
        None => (v.to_string(), String::new()),
    };
    let numbers = |core: &str| {
        let mut n = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        [(); 3].map(|_| n.next().unwrap_or(0))
    };
    let ((ac, ap), (bc, bp)) = (halves(a), halves(b));
    let pre = match (ap.is_empty(), bp.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => numeric_order(&ap, &bp),
    };
    numbers(&ac).cmp(&numbers(&bc)).then(pre)
}

/// `beta.2` before `beta.10`: runs of digits compare as numbers.
fn numeric_order(a: &str, b: &str) -> Ordering {
    let runs = |s: &str| {
        let mut out: Vec<(u64, String)> = Vec::new();
        for c in s.chars() {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((_, run)) if run.ends_with(|l: char| l.is_ascii_digit()) == digit => run.push(c),
                _ => out.push((0, c.to_string())),
            }
        }
        out.iter_mut().for_each(|(n, run)| *n = run.parse().unwrap_or(0));
        out
    };
    runs(a).cmp(&runs(b))
}

/// Whether `server` says it runs a release older than `since`. One that has
/// said none — This Mac, a dev build — never is.
pub fn older_than(server: Option<&Server>, since: &str) -> bool {
    server
        .filter(|s| s.id != LOCAL)
        .and_then(|s| s.release.as_deref())
        .is_some_and(|have| compare_versions(have, since).is_lt())
}

/// Whether a call failed because its server has never heard of the command.
pub fn is_unknown_command(e: &Error) -> bool {
    e.text.contains("unknown command")
}

impl Cloud {
    /// [`older_than`] by id, off the server list.
    pub fn server_older_than(&self, id: &str, since: &str) -> bool {
        older_than(self.server(id).as_ref(), since)
    }

    /// A server that predates what was asked of it, said as its one line.
    pub fn too_old(&self, server: &str) -> Error {
        Error {
            text: format!("{} needs an update", self.server_name(server)),
            too_old: Some(server.into()),
        }
    }

    /// Asks `server` to update itself: `restarting`, or `current` where its
    /// channel has nothing newer.
    pub fn update_server(&self, server: &str) -> impl Future<Output = Result<String, Error>> + Send + 'static {
        self.invoke(LOCAL, "update_server", serde_json::json!({ "server": server }))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::testing::{Fake, server};

    #[test]
    fn versions_order_by_number_a_prerelease_below_its_release() {
        assert!(compare_versions("0.27.0", "0.26.9").is_gt());
        assert!(compare_versions("0.10.0", "0.9.0").is_gt());
        assert!(compare_versions("0.27.0-beta.1", "0.27.0").is_lt());
        assert!(compare_versions("0.27.0-beta.10", "0.27.0-beta.2").is_gt());
        assert!(compare_versions("0.27.0", "0.27.0").is_eq());
    }

    fn vps(release: &str) -> Option<Server> {
        Some(server("vps", json!({ "release": release })))
    }

    #[test]
    fn a_server_is_held_to_the_release_a_feature_shipped_in() {
        assert!(older_than(vps("0.22.1").as_ref(), since::BOAT));
        assert!(!older_than(vps("0.24.0").as_ref(), since::BOAT));
        assert!(!older_than(vps("0.25.0-beta.1").as_ref(), since::BOAT));
        assert!(older_than(vps("0.24.0-beta.2").as_ref(), since::BOAT));
    }

    #[test]
    fn providers_are_refused_to_the_release_that_shipped_without_them() {
        assert!(older_than(vps("0.29.0").as_ref(), since::SANDBOXES));
        assert!(!older_than(vps("0.30.0").as_ref(), since::SANDBOXES));
    }

    #[test]
    fn a_server_that_has_said_no_release_is_never_asked() {
        assert!(!older_than(
            Some(&server("vps", json!({ "release": null }))),
            since::BOAT
        ));
        assert!(!older_than(
            Some(&server(LOCAL, json!({ "release": "0.1.0" }))),
            since::BOAT
        ));
        assert!(!older_than(None, since::BOAT));
    }

    #[tokio::test]
    async fn unknown_command_reads_as_the_server_needing_an_update() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        cloud.set_servers(vec![server("vps", json!({ "name": "VPS" }))]);
        fake.on("boat_connect", |_, _| Err("unknown command boat_connect".into()));
        fake.on("boat_account", |_, _| Err("Boat refused the key".into()));
        let old = cloud.invoke_newer::<Value>("vps", "boat_connect", json!({ "key": "k" }));
        let old = old.await.unwrap_err();
        assert_eq!(old.too_old.as_deref(), Some("vps"));
        assert_eq!(old.to_string(), "VPS needs an update");
        let other = cloud.invoke_newer::<Value>("vps", "boat_account", json!({}));
        assert_eq!(other.await.unwrap_err(), Error::new("Boat refused the key"));
    }
}

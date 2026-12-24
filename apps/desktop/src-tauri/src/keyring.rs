//! Keeps an agent Dray starts only to fill in a page away from a keyring that
//! would ask the reader for a password first (#2515).

use tokio::process::Command;

/// The desktop's default keyring, as far as storing or reading a key goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyring {
    /// Reads and stores with no prompt.
    Open,
    /// Asks for its password first.
    Locked,
    /// None made yet, or nothing here keeps one.
    Missing,
}

/// Points `command` at no session bus unless the default keyring is open, and
/// says which it was. omp stores a key there at every start, and agy and Codex
/// can keep a sign-in there, so each page that read one raised a prompt.
/// Never for a session: a prompt there is the reader's own to answer.
#[cfg(target_os = "linux")]
pub async fn keep_quiet(command: &mut Command) -> Keyring {
    let found = tokio::time::timeout(std::time::Duration::from_secs(3), default_keyring())
        .await
        .unwrap_or(Keyring::Missing);
    hide_unless_open(command, found);
    found
}

#[cfg(target_os = "linux")]
fn hide_unless_open(command: &mut Command, found: Keyring) {
    if found != Keyring::Open {
        // Set rather than removed: libsecret finds the bus on its own.
        command.env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent");
    }
}

/// Only Linux's keyrings ask.
#[cfg(not(target_os = "linux"))]
pub async fn keep_quiet(_command: &mut Command) -> Keyring {
    Keyring::Open
}

/// A keyring with no password still reads as locked until something opens it,
/// so a locked one is asked to open. One that needs its password answers with a
/// prompt's path, which nothing here opens, as in keyring.sh.
#[cfg(target_os = "linux")]
async fn default_keyring() -> Keyring {
    match bus::is_locked().await {
        None => Keyring::Missing,
        Some(false) => Keyring::Open,
        Some(true) if bus::opens_unasked().await => Keyring::Open,
        Some(true) => Keyring::Locked,
    }
}

#[cfg(target_os = "linux")]
const SERVICE: &str = "org.freedesktop.secrets";
#[cfg(target_os = "linux")]
const DEFAULT: &str = "/org/freedesktop/secrets/aliases/default";

#[cfg(all(target_os = "linux", feature = "desktop"))]
mod bus {
    use super::{DEFAULT, SERVICE};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

    /// `None` where there is no default keyring.
    pub async fn is_locked() -> Option<bool> {
        let read = async {
            let bus = zbus::Connection::session().await?;
            let args = ("org.freedesktop.Secret.Collection", "Locked");
            let said = bus.call_method(Some(SERVICE), DEFAULT, Some("org.freedesktop.DBus.Properties"), "Get", &args).await?;
            said.body().deserialize::<OwnedValue>()
        };
        read.await.ok()?.try_into().ok()
    }

    pub async fn opens_unasked() -> bool {
        let unlock = async {
            let bus = zbus::Connection::session().await?;
            let args = vec![ObjectPath::try_from(DEFAULT)?];
            let said = bus
                .call_method(Some(SERVICE), "/org/freedesktop/secrets", Some("org.freedesktop.Secret.Service"), "Unlock", &(args,))
                .await?;
            said.body().deserialize::<(Vec<OwnedObjectPath>, OwnedObjectPath)>()
        };
        unlock.await.is_ok_and(|(opened, _prompt)| !opened.is_empty())
    }
}

/// `dray-serve` carries no D-Bus of its own, so it asks through systemd's
/// `busctl`, as keyring.sh does. Without one it can't tell, and changes nothing.
#[cfg(all(target_os = "linux", not(feature = "desktop")))]
mod bus {
    use super::{DEFAULT, SERVICE};

    async fn busctl(args: &[&str]) -> std::io::Result<String> {
        let out = tokio::process::Command::new("busctl")
            .arg("--user")
            .args(args)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output()
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// `None` where there is no default keyring.
    pub async fn is_locked() -> Option<bool> {
        match busctl(&["get-property", SERVICE, DEFAULT, "org.freedesktop.Secret.Collection", "Locked"]).await {
            Ok(said) => super::read_locked(&said),
            Err(_) => Some(false),
        }
    }

    pub async fn opens_unasked() -> bool {
        let unlock = ["call", SERVICE, "/org/freedesktop/secrets", "org.freedesktop.Secret.Service", "Unlock", "ao", "1", DEFAULT];
        busctl(&unlock).await.is_ok_and(|said| super::read_opened(&said))
    }
}

/// `busctl`'s answer: `b false`, `b true`, or nothing where no keyring is.
#[cfg(any(test, all(target_os = "linux", not(feature = "desktop"))))]
fn read_locked(said: &str) -> Option<bool> {
    match said.trim() {
        "b false" => Some(false),
        "b true" => Some(true),
        _ => None,
    }
}

/// `busctl`'s answer to `Unlock`: how many opened, which, and a prompt's path.
#[cfg(any(test, all(target_os = "linux", not(feature = "desktop"))))]
fn read_opened(said: &str) -> bool {
    said.trim().strip_prefix("aoo ").is_some_and(|rest| !rest.starts_with("0 "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busctl_answers_are_read() {
        assert_eq!(read_locked("b false\n"), Some(false));
        assert_eq!(read_locked("b true\n"), Some(true));
        assert_eq!(read_locked(""), None);
        assert!(read_opened("aoo 1 \"/org/freedesktop/secrets/aliases/default\" \"/\"\n"));
        assert!(!read_opened("aoo 0 \"/org/freedesktop/secrets/prompt/u1\"\n"), "it wants a password");
        assert!(!read_opened(""));
    }

    /// Hidden while open too, omp's encrypted sign-ins would read as signed out.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_look_reaches_the_keyring_only_while_it_is_open() {
        for (found, hidden) in [(Keyring::Open, false), (Keyring::Locked, true), (Keyring::Missing, true)] {
            let mut command = Command::new("omp");
            hide_unless_open(&mut command, found);
            assert_eq!(command.as_std().get_envs().count() > 0, hidden, "{found:?}");
        }
    }
}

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
/// says which it was. omp stores a key there at every start, and asked
/// "Choose password for new keyring" each time a page read its sign-ins.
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

/// Asking whether it is locked never unlocks it, so this raises no prompt.
#[cfg(all(target_os = "linux", feature = "desktop"))]
async fn default_keyring() -> Keyring {
    use secret_service::{EncryptionType, SecretService};
    let locked = async {
        let service = SecretService::connect(EncryptionType::Plain).await?;
        let default = service.get_default_collection().await?;
        default.is_locked().await
    };
    match locked.await {
        Ok(false) => Keyring::Open,
        Ok(true) => Keyring::Locked,
        Err(_) => Keyring::Missing,
    }
}

/// `dray-serve` carries no D-Bus of its own, so it asks through systemd's
/// `busctl`, as keyring.sh does. Without one it can't tell, and changes nothing.
#[cfg(all(target_os = "linux", not(feature = "desktop")))]
async fn default_keyring() -> Keyring {
    let asked = Command::new("busctl")
        .args(["--user", "get-property", "org.freedesktop.secrets"])
        .args(["/org/freedesktop/secrets/aliases/default", "org.freedesktop.Secret.Collection", "Locked"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await;
    match asked {
        Ok(out) => read_locked(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Keyring::Open,
    }
}

/// `busctl`'s answer: `b false`, `b true`, or nothing where no keyring is.
#[cfg(any(test, all(target_os = "linux", not(feature = "desktop"))))]
fn read_locked(said: &str) -> Keyring {
    match said.trim() {
        "b false" => Keyring::Open,
        "b true" => Keyring::Locked,
        _ => Keyring::Missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unlocked_keyring_is_open() {
        assert_eq!(read_locked("b false\n"), Keyring::Open);
        assert_eq!(read_locked("b true\n"), Keyring::Locked);
        assert_eq!(read_locked(""), Keyring::Missing);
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

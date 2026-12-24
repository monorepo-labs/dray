//! Running out of an AppImage: a mount that lives only as long as the app
//! does, and paths its AppRun put in the environment (`serve::appimage_*`,
//! which the core builds for the Tauri app alone).

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

fn mount() -> PathBuf {
    std::env::temp_dir().join(".mount_")
}

fn in_mount(path: std::io::Result<PathBuf>) -> bool {
    path.is_ok_and(|p| p.to_string_lossy().starts_with(&*mount().to_string_lossy()))
}

/// Whether this binary really runs from an AppImage's mount. A terminal started
/// from some other AppImage hands `$APPIMAGE` down to anything run in it.
pub fn running() -> bool {
    file().is_some()
}

/// The AppImage itself, which outlives the mount: what to start the app or its
/// server from, and what an update replaces.
pub fn file() -> Option<PathBuf> {
    let file = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty())?;
    in_mount(std::env::current_exe()).then(|| file.into())
}

/// Drops the desktop entry this AppImage wrote for `scheme` where it was
/// before, which Rune takes for another program's and leaves as it is.
pub fn forget_moved(scheme: &str) {
    let named = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let data = named.or_else(|| Some(std::env::home_dir()?.join(".local/share")));
    let (Some(file), Some(data)) = (file(), data) else {
        return;
    };
    let Some(stem) = file.file_stem() else { return };
    let mut entry = data.join("applications").join(stem).into_os_string();
    entry.push(".desktop");
    let written = std::fs::read_to_string(&entry).unwrap_or_default();
    if is_moved(&written, scheme, &file)
        && let Err(e) = std::fs::remove_file(&entry)
    {
        log::warn!("could not drop the old desktop entry: {e}");
    }
}

/// Whether Rune wrote `entry`, to open `scheme` with another file than this
/// one. A launcher the reader made is theirs.
fn is_moved(entry: &str, scheme: &str, file: &Path) -> bool {
    entry.lines().any(|line| line == "X-Rune-Managed=true")
        && entry.contains(&format!("x-scheme-handler/{scheme}"))
        && !entry.contains(&*file.to_string_lossy())
}

/// The environment changes that take back what AppRun added, for what the app
/// spawns: inherited as is, a child loads the bundle's libraries and pins its
/// mount. `None` means remove.
pub fn env_undo() -> Vec<(OsString, Option<OsString>)> {
    undo_mount_entries(std::env::vars_os(), mount().as_os_str().as_bytes())
}

fn undo_mount_entries(
    vars: impl Iterator<Item = (OsString, OsString)>,
    mount: &[u8],
) -> Vec<(OsString, Option<OsString>)> {
    let mut undo = Vec::new();
    for (key, value) in vars {
        if key == "APPIMAGE" {
            continue;
        }
        let bytes = value.as_bytes();
        if !bytes.windows(mount.len()).any(|w| w == mount) {
            continue;
        }
        let kept: Vec<&[u8]> = bytes
            .split(|b| *b == b':')
            .filter(|entry| !entry.is_empty() && !entry.starts_with(mount))
            .collect();
        let value = (!kept.is_empty()).then(|| OsString::from_vec(kept.join(&b':')));
        undo.push((key, value));
    }
    undo
}

/// Home, where this process stands inside the mount: a child keeping that as
/// its own keeps the mount busy.
pub fn safe_cwd() -> Option<PathBuf> {
    in_mount(std::env::current_dir()).then(|| std::env::home_dir().unwrap_or_else(|| PathBuf::from("/")))
}

/// Marks every inherited descriptor close-on-exec. The runtime hands the app
/// its keepalive pipe and its mountpoint without the flag, and unmounts only
/// once every holder is gone. Call before anything is spawned.
pub fn cloexec() {
    if !running() {
        return;
    }
    let Ok(fds) = std::fs::read_dir("/proc/self/fd") else {
        return;
    };
    let fds: Vec<i32> = fds
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect();
    for fd in fds.into_iter().filter(|fd| *fd > 2) {
        // SAFETY: flags on descriptors this process holds; a closed one answers an error.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_own_entry_from_before_it_moved() {
        let entry =
            "[Desktop Entry]\nExec=\"/old/Dray.AppImage\" %u\nMimeType=x-scheme-handler/dray;\nX-Rune-Managed=true\n";
        assert!(is_moved(entry, "dray", "/new/Dray.AppImage".as_ref()));
        assert!(!is_moved(entry, "dray", "/old/Dray.AppImage".as_ref()));
        assert!(!is_moved(
            "[Desktop Entry]\nExec=other\n",
            "dray",
            "/new/Dray.AppImage".as_ref()
        ));
        let by_hand = entry.replace("X-Rune-Managed=true\n", "");
        assert!(!is_moved(&by_hand, "dray", "/new/Dray.AppImage".as_ref()));
        assert!(!is_moved("", "dray", "/new/Dray.AppImage".as_ref()), "never written");
    }
}

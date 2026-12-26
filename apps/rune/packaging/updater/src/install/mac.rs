//! Swapping one `.app` for another, as Tauri's updater does it
//! (tauri-plugin-updater, Apache-2.0 or MIT): never a moment with none there.

use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Puts the `.app` in `archive` where `app` is.
pub fn replace(app: &Path, archive: &Path) -> Result<(), String> {
    let staged = Staging::beside(app).map_err(|e| format!("nowhere to unpack the update: {e}"))?;
    let out = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(&staged.0)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "could not unpack the update: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let new = bundle_in(&staged.0).ok_or("the update holds no app")?;
    let backup = staged.0.join("previous");
    // The folder's own mode decides who may open the app.
    std::fs::set_permissions(&new, PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
    let moved = match swap(app, &new) {
        Err(e) if e.kind() != io::ErrorKind::PermissionDenied => exchange(app, &new, &backup),
        done => done,
    };
    let moved = match moved {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => as_admin(app, &new, &backup),
        done => done.map_err(|e| format!("{}: {e}", app.display())),
    };
    if let Err(e) = moved {
        if app.exists() || !backup.exists() {
            return Err(e);
        }
        // The only copy left, so the folder it is in must stay.
        std::mem::forget(staged);
        return Err(format!("{e}; the previous app is at {}", backup.display()));
    }
    // Launch Services reads the bundle again once its date moves.
    let _ = Command::new("/usr/bin/touch").arg(app).status();
    Ok(())
}

fn bundle_in(folder: &Path) -> Option<PathBuf> {
    let mut found = std::fs::read_dir(folder).ok()?.flatten().map(|f| f.path());
    found.find(|f| f.extension().is_some_and(|e| e == "app") && f.join("Contents/MacOS").is_dir())
}

/// A folder of our own on the app's volume, since a rename crosses none.
struct Staging(PathBuf);

impl Staging {
    fn beside(app: &Path) -> io::Result<Staging> {
        let volume = std::fs::symlink_metadata(app)?.dev();
        let mut last = io::Error::other("no folder on the app's volume");
        for folder in [Some(std::env::temp_dir()), app.parent().map(Into::into)] {
            let Some(folder) = folder.filter(|f| f.metadata().is_ok_and(|m| m.dev() == volume)) else {
                continue;
            };
            let folder = folder.join(format!(".dray-update-{}", ui_base::new_id()));
            let mut made = std::fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
            match made.create(&folder) {
                Ok(()) => return Ok(Staging(folder)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Trades the two places in one step, which APFS can do.
#[cfg(target_os = "macos")]
fn swap(app: &Path, new: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let from = CString::new(new.as_os_str().as_bytes())?;
    let to = CString::new(app.as_os_str().as_bytes())?;
    // SAFETY: two strings that outlive a call which only reads them.
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(not(target_os = "macos"))]
fn swap(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Two renames, for a disk that can't [`swap`]. The first is undone where the
/// second fails.
fn exchange(app: &Path, new: &Path, backup: &Path) -> io::Result<()> {
    std::fs::rename(app, backup)?;
    std::fs::rename(new, app).inspect_err(|_| {
        let _ = std::fs::rename(backup, app);
    })
}

/// [`swap`] for a shell, which has no command for it: `osascript` can call it,
/// and is on every Mac. It says which it was, so a swap that did happen is
/// never followed by moves that would undo it.
const SWAP_JS: &str = r#"function run(argv) {
  ObjC.import("stdio");
  return $.renamex_np(argv[0], argv[1], 2) === 0 ? "swapped" : "failed";
}"#;

/// For a reader who may not write to `/Applications`, behind macOS's own
/// password prompt.
fn as_admin(app: &Path, new: &Path, backup: &Path) -> Result<(), String> {
    let script = format!(
        "do shell script {} with administrator privileges",
        applescript(&admin_command(app, new, backup))
    );
    let out = Command::new("/usr/bin/osascript").args(["-e", &script]).output();
    let out = out.map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "could not move the new app into place: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

fn admin_command(app: &Path, new: &Path, backup: &Path) -> String {
    let quoted = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"));
    let (js, app, new, backup) = (quoted(SWAP_JS.as_ref()), quoted(app), quoted(new), quoted(backup));
    format!(
        "case \"$(/usr/bin/osascript -l JavaScript -e {js} {new} {app} 2>/dev/null)\" in \
         swapped) rm -rf {new};; \
         failed) mv -f {app} {backup} && {{ mv -f {new} {app} || {{ mv -f {backup} {app}; exit 1; }}; }} && rm -rf {backup};; \
         *) exit 1;; esac"
    )
}

fn applescript(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        let folder = std::env::temp_dir().join(ui_base::new_id());
        std::fs::create_dir(&folder).unwrap();
        folder
    }

    fn bundle(at: &Path, says: &str) {
        std::fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        std::fs::write(at.join("Contents/MacOS/dray"), says).unwrap();
    }

    fn says(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/MacOS/dray")).unwrap()
    }

    #[test]
    fn the_app_in_the_archive_takes_the_others_place() {
        let dir = folder();
        let app = dir.join("It's Dray.app");
        bundle(&app, "old");
        bundle(&dir.join("made/Dray.app"), "new");
        let archive = dir.join("Dray.app.tar.gz");
        let packed = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(dir.join("made"))
            .arg("Dray.app")
            .status();
        assert!(packed.unwrap().success());
        replace(&app, &archive).unwrap();
        assert_eq!(says(&app), "new");
        assert_eq!(app.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        std::fs::write(&archive, "torn").unwrap();
        assert!(replace(&app, &archive).is_err());
        assert_eq!(says(&app), "new", "and stays through one that would not unpack");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_app_that_would_not_move_in_leaves_the_old_one() {
        let dir = folder();
        let app = dir.join("Dray.app");
        bundle(&app, "old");
        assert!(exchange(&app, &dir.join("gone"), &dir.join("backup")).is_err());
        assert_eq!(says(&app), "old");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Off a Mac there is no `osascript`, so its answer is written in.
    #[test]
    fn the_admins_command_moves_paths_with_quotes_in_them() {
        for answer in ["swapped", "failed", ""] {
            let dir = folder();
            let app = dir.join("It's \"Dray\".app");
            let (new, backup) = (dir.join("ne'w"), dir.join("backup"));
            bundle(&app, "old");
            bundle(&new, "new");
            let command = admin_command(&app, &new, &backup);
            let (start, rest) = command.split_once("$(").unwrap();
            let (_, rest) = rest.split_once(")\" in").unwrap();
            let command = format!("{start}{answer}\" in{rest}");
            let ran = Command::new("/bin/sh").args(["-c", &command]).status().unwrap();
            assert_eq!(ran.success(), !answer.is_empty(), "{answer}");
            assert_eq!(says(&app), if answer == "failed" { "new" } else { "old" }, "{answer}");
            assert_eq!(new.exists(), answer.is_empty(), "{answer}");
            assert!(!backup.exists());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

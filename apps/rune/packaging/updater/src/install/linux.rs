//! An AppImage is one file, renamed over. A `.deb` is the system's, and asks.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Puts `new` in `app`'s place. Written beside it first, so there is a whole
/// app under that name at every moment, and the copy that runs keeps its own.
pub fn appimage(app: &Path, new: &Path) -> Result<(), String> {
    if !starts_with(new, b"\x7fELF") {
        return Err("the update is no AppImage".into());
    }
    let name = app.file_name().unwrap_or_default().to_string_lossy();
    let beside = app.with_file_name(format!(".{name}.update"));
    let put = || -> std::io::Result<()> {
        let mode = app.metadata()?.permissions().mode();
        std::fs::copy(new, &beside)?;
        std::fs::set_permissions(&beside, PermissionsExt::from_mode(mode | 0o100))?;
        std::fs::File::open(&beside)?.sync_all()?;
        std::fs::rename(&beside, app)
    };
    put().map_err(|e| {
        let _ = std::fs::remove_file(&beside);
        format!("{}: {e}", app.display())
    })
}

/// Installs `new` as root: through the desktop's own prompt, then a password
/// asked for here where the desktop has no such prompt, then a terminal's.
pub fn deb(new: &Path) -> Result<(), String> {
    if !starts_with(new, b"!<arch>\n") {
        return Err("the update is no .deb".into());
    }
    let ran = |command: &mut Command| command.status().is_ok_and(|s| s.success());
    let dpkg = |with: &str| {
        let mut command = Command::new(with);
        command.args(["dpkg", "-i"]).arg(new);
        command
    };
    if ran(&mut dpkg("pkexec")) || password().is_some_and(|word| sudo(&word, new)) || ran(&mut dpkg("sudo")) {
        return Ok(());
    }
    Err("the package was not installed".into())
}

fn password() -> Option<String> {
    let asked = "Enter your password to install the update:";
    let title = "--title=Authentication Required";
    let text = format!("--text={asked}");
    let ask = |with: &str, args: &[&str]| {
        let out = Command::new(with).args(args).output().ok()?;
        let word = String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string();
        out.status.success().then_some(word)
    };
    ask("zenity", &["--password", title, &text]).or_else(|| ask("kdialog", &["--password", asked]))
}

fn sudo(word: &str, new: &Path) -> bool {
    let mut command = Command::new("sudo");
    command.args(["-S", "dpkg", "-i"]).arg(new);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{word}");
    }
    child.wait().is_ok_and(|s| s.success())
}

fn starts_with(file: &Path, magic: &[u8]) -> bool {
    use std::io::Read;
    let mut head = vec![0; magic.len()];
    let read = std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut head));
    read.is_ok() && head == magic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_is_replaced_whole_and_stays_runnable() {
        let dir = std::env::temp_dir().join(ui_base::new_id());
        std::fs::create_dir(&dir).unwrap();
        let (app, new) = (dir.join("My Dray.AppImage"), dir.join("new"));
        std::fs::write(&app, "old").unwrap();
        std::fs::set_permissions(&app, PermissionsExt::from_mode(0o750)).unwrap();
        std::fs::write(&new, "not one").unwrap();
        assert!(appimage(&app, &new).is_err());
        assert_eq!(std::fs::read(&app).unwrap(), b"old");
        std::fs::write(&new, b"\x7fELF new").unwrap();
        appimage(&app, &new).unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), b"\x7fELF new");
        assert_eq!(app.metadata().unwrap().permissions().mode() & 0o777, 0o750);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing left beside it");
        assert!(deb(&new).is_err(), "and never handed to dpkg");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

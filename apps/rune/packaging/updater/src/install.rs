//! Putting a checked release in the place of this app, and starting it.

use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", all(test, unix)))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod mac;
#[cfg(windows)]
mod windows;

/// How this app was installed, which says what replaces it.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
pub enum Kind {
    /// The `.app`'s folder.
    Mac(PathBuf),
    /// The AppImage's own file, which outlives the mount it runs from.
    AppImage(PathBuf),
    Deb,
    Nsis,
    Msi,
}

/// Which half went wrong, as the two have opposite cures: press again, or quit
/// and open what is already in place.
#[derive(Clone, Debug, PartialEq)]
pub enum Failed {
    Install(String),
    // The installer opens the app itself there.
    #[cfg_attr(windows, allow(dead_code))]
    Relaunch(String),
}

impl Failed {
    /// The word a screen goes by, never the message.
    pub fn stage(&self) -> &'static str {
        match self {
            Failed::Install(_) => "install",
            Failed::Relaunch(_) => "relaunch",
        }
    }
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (Failed::Install(said) | Failed::Relaunch(said)) = self;
        f.write_str(said)
    }
}

impl Kind {
    /// This copy's own.
    pub fn here() -> Result<Kind, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        #[cfg(target_os = "linux")]
        if let Some(file) = part_desktop::appimage::file() {
            return Ok(Kind::AppImage(std::fs::canonicalize(&file).unwrap_or(file)));
        }
        Kind::of(&exe).ok_or_else(|| format!("{} was not installed by a release", exe.display()))
    }

    fn of(exe: &Path) -> Option<Kind> {
        if cfg!(target_os = "macos") {
            // `Dray.app/Contents/MacOS/dray`
            let bundle = exe.ancestors().nth(3)?;
            return (bundle.extension()? == "app").then(|| Kind::Mac(bundle.into()));
        }
        if cfg!(windows) {
            // The NSIS installer leaves its own beside the app; an MSI has none.
            let nsis = exe.with_file_name("uninstall.exe").exists();
            return Some(if nsis { Kind::Nsis } else { Kind::Msi });
        }
        exe.starts_with("/usr").then_some(Kind::Deb)
    }

    /// What a feed files this one's release under, the likeliest first.
    pub fn keys(&self) -> Vec<String> {
        let arch = std::env::consts::ARCH;
        let (own, any) = match self {
            Kind::Mac(_) => ("darwin", Some("app")),
            Kind::AppImage(_) => ("linux", Some("appimage")),
            Kind::Deb => return vec![format!("linux-{arch}-deb")],
            Kind::Nsis => return vec![format!("windows-{arch}-nsis")],
            Kind::Msi => return vec![format!("windows-{arch}-msi")],
        };
        let named = any.map(|kind| format!("{own}-{arch}-{kind}"));
        named.into_iter().chain([format!("{own}-{arch}")]).collect()
    }

    /// The ending its file wants: `dpkg` and Windows go by it.
    pub fn ending(&self) -> &'static str {
        match self {
            Kind::Mac(_) => "app.tar.gz",
            Kind::AppImage(_) => "AppImage",
            Kind::Deb => "deb",
            Kind::Nsis => "exe",
            Kind::Msi => "msi",
        }
    }

    /// Puts `file` where this app is. On Windows, only sets that going: the
    /// installer waits for this app to end, and starts the new one itself.
    pub fn install(&self, file: &Path) -> Result<(), Failed> {
        let done = match self {
            #[cfg(target_os = "linux")]
            Kind::AppImage(app) => linux::appimage(app, file),
            #[cfg(target_os = "linux")]
            Kind::Deb => linux::deb(file),
            #[cfg(target_os = "macos")]
            Kind::Mac(app) => mac::replace(app, file),
            #[cfg(windows)]
            Kind::Nsis => windows::nsis(file),
            #[cfg(windows)]
            Kind::Msi => windows::msi(file),
            _ => Err("not a kind this system has".into()),
        };
        done.map_err(Failed::Install)
    }

    /// Has what was installed open once this app has ended.
    pub fn relaunch(&self) -> Result<(), Failed> {
        #[cfg(unix)]
        {
            let done = match self {
                Kind::Mac(app) => after_exit(&["/usr/bin/open".as_ref(), app.as_os_str()]),
                Kind::AppImage(app) => after_exit(&[app.as_os_str()]),
                // Where the package puts it, whatever this copy was opened by.
                _ => after_exit(&["/usr/bin/dray-app".as_ref()]),
            };
            done.map_err(|e| Failed::Relaunch(format!("could not start the relaunch: {e}")))
        }
        #[cfg(windows)]
        Ok(())
    }
}

/// `$1` is the pid to outlive, and the rest what to run then. It gives up
/// waiting after 30 seconds: past that the app hangs, and opening it again at
/// worst brings the old one forward.
#[cfg(unix)]
const AFTER_EXIT: &str = r#"pid=$1; shift; n=0
while [ $n -lt 300 ] && kill -0 "$pid" 2>/dev/null; do sleep 0.1; n=$((n+1)); done
exec "$@""#;

/// Runs `command` once this process is gone. Before then a second copy finds
/// this one still open, hands over to it and quits; and on a Mac it would have
/// a Dock tile of its own, beside the pinned one (#1772).
#[cfg(unix)]
fn after_exit(command: &[&std::ffi::OsStr]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut waiting = Command::new("/bin/sh");
    waiting.args(["-c", AFTER_EXIT, "sh", &std::process::id().to_string()]);
    waiting.args(command);
    waiting.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    waiting.process_group(0);
    // A new AppImage adds its own mount's paths. This one's would load its
    // libraries, and hold its mount open.
    #[cfg(target_os = "linux")]
    {
        use part_desktop::appimage;
        if let Some(folder) = appimage::safe_cwd() {
            waiting.current_dir(folder);
        }
        for (name, value) in appimage::env_undo() {
            match value {
                Some(value) => waiting.env(name, value),
                None => waiting.env_remove(name),
            };
        }
    }
    waiting.spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_knows_how_it_was_installed() {
        #[cfg(target_os = "linux")]
        {
            assert_eq!(Kind::of("/usr/bin/dray-app".as_ref()), Some(Kind::Deb));
            assert_eq!(Kind::of("/home/x/target/debug/dray-rune".as_ref()), None);
        }
        #[cfg(target_os = "macos")]
        {
            let bundle = Kind::Mac("/Applications/Dray.app".into());
            assert_eq!(
                Kind::of("/Applications/Dray.app/Contents/MacOS/dray".as_ref()),
                Some(bundle)
            );
            assert_eq!(Kind::of("/x/target/debug/dray-rune".as_ref()), None);
        }
    }

    #[test]
    fn each_kind_has_its_own_file_in_the_feed() {
        let arch = std::env::consts::ARCH;
        let appimage = Kind::AppImage("/x".into()).keys();
        assert_eq!(appimage, [format!("linux-{arch}-appimage"), format!("linux-{arch}")]);
        let mac = Kind::Mac("/x".into()).keys();
        assert_eq!(mac, [format!("darwin-{arch}-app"), format!("darwin-{arch}")]);
        // The bare name is an AppImage, which `dpkg` would refuse.
        assert_eq!(Kind::Deb.keys(), [format!("linux-{arch}-deb")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_relaunch_waits_for_the_old_app_to_end() {
        let made = std::env::temp_dir().join(ui_base::new_id());
        let mut old = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let mut waiting = std::process::Command::new("/bin/sh")
            .args(["-c", AFTER_EXIT, "sh", &old.id().to_string(), "touch"])
            .arg(&made)
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!made.exists());
        old.kill().unwrap();
        old.wait().unwrap();
        assert!(waiting.wait().unwrap().success());
        assert!(made.exists());
        std::fs::remove_file(made).unwrap();
    }
}

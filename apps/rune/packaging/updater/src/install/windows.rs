//! Both installers are programs that outlive this one. They ask for no more
//! than progress, wait for the app to end, and open the new one.

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn nsis(file: &Path) -> Result<(), String> {
    // Passive; an update, which keeps the reader's settings; and reopen.
    start(Command::new(file).args(["/P", "/UPDATE", "/R"]))
}

pub fn msi(file: &Path) -> Result<(), String> {
    let root = std::env::var_os("SYSTEMROOT").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    let mut msiexec = Command::new(root.join("System32\\msiexec.exe"));
    msiexec.arg("/i").arg(file);
    start(msiexec.args(["/passive", "/promptrestart", "AUTOLAUNCHAPP=True"]))
}

fn start(command: &mut Command) -> Result<(), String> {
    command.spawn().map(drop).map_err(|e| e.to_string())
}

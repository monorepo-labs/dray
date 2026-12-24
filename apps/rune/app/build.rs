//! Windows reads a program's icon, version and manifest off the `.exe`: the
//! installer's shortcuts, Explorer and the taskbar all show what is in there.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows();
}

#[cfg(windows)]
fn windows() {
    use rune_update::win_install::resources::{Resources, embed};
    use std::path::Path;

    let conf = "../../desktop/src-tauri/tauri.conf.json";
    println!("cargo:rerun-if-changed={conf}");
    let conf = std::fs::read_to_string(conf).expect("the app's config");
    let version = conf
        .lines()
        .find_map(|l| l.strip_prefix("  \"version\": \"")?.split('"').next())
        .expect("a version in it");
    let icon = Path::new("../../desktop/src-tauri/icons/icon.ico");
    let manifest = Path::new("../packaging/windows/dray-app.manifest");
    embed(&Resources::new(icon, manifest, "dray-app.exe", version).names("Dray", "Dray", "Dray")).unwrap();
}

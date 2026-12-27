//! Copies `rune-runtime` out of Cargo's own checkout of Rune and patches the copy, then
//! writes the modules our `lib.rs` declares to `src`, which git ignores.

#[path = "../patched.rs"]
mod patched;

use std::path::{Path, PathBuf};
use std::{env, fs};

const PATCH: &str = "pictures-in-place.patch";

fn main() {
    patched::write("rune-runtime", &["src"], PATCH);

    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let copy = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("rune-runtime/src");
    for file in fs::read_dir(&copy).unwrap().map(|entry| entry.unwrap().path()) {
        // By path, a module looks for its own beside it.
        let folder = file.with_extension("");
        if file.is_file() && folder.is_dir() {
            let name = folder.file_name().unwrap().display();
            let text = fs::read_to_string(&file).unwrap();
            let text = text.replace(&format!("#[path = \"{name}/"), "#[path = \"");
            fs::write(folder.join("mod.rs"), text).unwrap();
            fs::remove_file(file).unwrap();
        }
    }
    // Two builds may be at it at once, as for a Mac's two chips.
    let one = fs::File::create(here.join("src.lock")).unwrap();
    one.lock().unwrap();
    let src = here.join("src");
    sync_dir(&copy, &src);
    // Gone with a `git clean` or a change of branch, it is written again. Newer than this
    // run, Cargo would run it, and compile Rune, once more.
    let root = src.join("lib.rs");
    let then = fs::metadata(here.join(PATCH)).and_then(|of| of.modified()).unwrap();
    let file = fs::File::options().write(true).open(&root).unwrap();
    file.set_modified(then).unwrap();
    println!("cargo::rerun-if-changed={}", root.display());
    println!("cargo::rerun-if-changed=lib.rs");

    // An `include!` can't carry a module whose names shadow a glob's.
    let root = copy.join("lib.rs");
    let mut text = fs::read_to_string(&root).unwrap();
    let ours = fs::read_to_string(here.join("lib.rs")).unwrap();
    for declared in ours.lines().filter(|line| line.starts_with("pub mod ")) {
        text = text.replacen(&format!("\n{declared}\n"), "\n", 1);
    }
    fs::write(&root, text).unwrap();
}

/// Makes `to` the same as `from`, leaving alone what already is, or it is compiled again.
fn sync_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(to).unwrap().map(Result::unwrap) {
        let (old, new) = (entry.path(), from.join(entry.file_name()));
        if old.is_dir() && !new.is_dir() {
            fs::remove_dir_all(old).unwrap();
        } else if old.is_file() && !new.is_file() {
            fs::remove_file(old).unwrap();
        }
    }
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if src.is_dir() {
            sync_dir(&src, &dst);
        } else {
            let text = fs::read(&src).unwrap();
            if fs::read(&dst).ok().as_ref() != Some(&text) {
                fs::write(dst, text).unwrap();
            }
        }
    }
}

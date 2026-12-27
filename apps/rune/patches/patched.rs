//! What the crates here share: their source out of Cargo's own checkout of Rune, with our patch on it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

/// Copies `dirs` of Rune's crate `name` into `OUT_DIR/<name>` and applies `patch` to its `src`.
pub fn write(name: &str, dirs: &[&str], patch: &str) {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../patched.rs");
    println!("cargo::rerun-if-changed={patch}");

    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let copy = out.join(name);
    let _ = fs::remove_dir_all(&copy);
    let rune = rune(&here, name);
    for dir in dirs {
        copy_dir(&rune.join(name).join(dir), &copy.join(dir));
    }

    let patched = Command::new("git")
        .args(["apply", "--ignore-whitespace"])
        .arg(here.join(patch))
        .current_dir(copy.join("src"))
        // `target` is ignored by the repo around it, and there git would skip every file.
        .env("GIT_CEILING_DIRECTORIES", &out)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .status()
        .expect("git, to patch Rune");
    assert!(
        patched.success(),
        "{patch} no longer applies to the pinned Rune: see patches/{name}/README.md"
    );

    // What `include!` can't carry: a file's inner docs and attributes.
    let root = copy.join("src/lib.rs");
    let text = fs::read_to_string(&root).unwrap();
    fs::write(&root, without_head(&text)).unwrap();
}

/// Cargo's checkout of Rune at the commit the workspace pins. It is there before anything
/// builds, `rune-core` coming from it too.
fn rune(here: &Path, name: &str) -> PathBuf {
    let pins = fs::read_to_string(here.join("../../Cargo.toml")).unwrap();
    let rev = pins
        .lines()
        .find(|line| line.starts_with("rune = "))
        .and_then(|line| line.split("rev = \"").nth(1)?.split('"').next())
        .expect("the pin of `rune` in the workspace's Cargo.toml");
    let cargo = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".cargo")))
        .expect("Cargo's home");
    // checkouts/<repo>-<hash>/<the commit, cut short>
    let repos = fs::read_dir(cargo.join("git/checkouts")).expect("Cargo's git checkouts");
    repos
        .flatten()
        .filter(|repo| repo.file_name().to_string_lossy().starts_with("rune-"))
        .flat_map(|repo| fs::read_dir(repo.path()).into_iter().flatten().flatten())
        .filter(|at| rev.starts_with(&*at.file_name().to_string_lossy()))
        .map(|at| at.path().join("crates"))
        .find(|crates| crates.join(name).is_dir())
        .unwrap_or_else(|| panic!("no checkout of Rune {rev} in {}", cargo.display()))
}

/// Everything from the first `pub mod` on.
fn without_head(lib: &str) -> &str {
    &lib[lib.find("\npub mod ").expect("the crate's modules")..]
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&src, &dst);
        } else {
            fs::write(dst, fs::read(src).unwrap()).unwrap();
        }
    }
}

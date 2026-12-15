//! The relay's modules name `crate::Relay` and `crate::Keys`, which its
//! main.rs defines beside `fn main`. So this crate's root takes that file
//! whole, minus its `mod` lines (declared here by path instead) and with its
//! `main` renamed: the relay's own code, not a copy kept by hand.

fn main() {
    let src = "../../apps/relay/src/main.rs";
    println!("cargo:rerun-if-changed={src}");
    let text = std::fs::read_to_string(src).expect("apps/relay/src/main.rs");
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("mod ") && t.ends_with(';') || t.starts_with("//!") || t == "#[tokio::main]" {
            continue;
        }
        out.push_str(&line.replace("async fn main()", "async fn relay_main()"));
        out.push('\n');
    }
    assert!(out.contains("async fn relay_main()"), "the relay's main moved; update build.rs");
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("relay_root.rs");
    std::fs::write(dest, out).unwrap();
}

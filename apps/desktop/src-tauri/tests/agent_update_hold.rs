//! A send landing while the app updates an agent in place, from a phone say,
//! waits for the files to be whole rather than starting on half of them. Its
//! own test binary, since it moves `DRAY_HOME` and `PATH` for the process.
#![cfg(unix)]

use ade_lib::events::ApprovalPolicy;
use ade_lib::harness::Harness;
use ade_lib::models::{Effort, ModelId};
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

/// Needs `lib` beside it to run, which `pi update` takes away for a second,
/// and leaves `broken` behind where it was started without.
const PI: &str = r#"#!/bin/bash
here=$(dirname "$0")
if [ "$1" = --version ]; then echo 1.0.0; exit; fi
if [ "$1" = update ]; then rm "$here/lib"; touch "$here/started"; sleep 1; touch "$here/lib"; exit; fi
[ -f "$here/lib" ] || { touch "$here/broken"; echo "Cannot find module" >&2; exit 1; }
while IFS= read -r line; do
  id=$(sed -n 's/.*"id":"\([^"]*\)".*/\1/p' <<< "$line")
  echo '{"id":"'$id'","type":"response","command":"any","success":true,"data":{}}'
done
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_send_waits_out_the_apps_own_agent_update() {
    let root = std::env::temp_dir().join(format!("dray-update-hold-{}", std::process::id()));
    let (bin, project) = (root.join("bin"), root.join("project"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(bin.join("pi"), PI).unwrap();
    std::fs::write(bin.join("lib"), "").unwrap();
    std::fs::set_permissions(bin.join("pi"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", root.join("home"));
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));

    let update = tokio::spawn(ade_lib::agent_updates::update_agent(Harness::Pi));
    for _ in 0..200 {
        if bin.join("started").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(bin.join("started").exists(), "the update never started");

    let sent = manager()
        .send_msg(
            "0193d1a0-0000-7000-8000-000000002463", "hello", &[], &[], Harness::Pi, ModelId::new(""), None::<Effort>,
            ApprovalPolicy::default(), false, &project.to_string_lossy(), None, false, None, None, true, None, false,
            Some("title"), None, None, None, &Sink::new(|_, _| {}),
        )
        .await;
    assert!(!bin.join("broken").exists(), "the send ran on half-written files: {:?}", sent.err());
    assert!(sent.is_ok(), "{:?}", sent.err());
    update.abort();
    std::fs::remove_dir_all(&root).ok();
}

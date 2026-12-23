//! A task started while pi has no sign-in, then again once it has one. Its own
//! test binary, since it moves `DRAY_HOME` and `PATH` for the process.
#![cfg(unix)]

use ade_lib::events::ApprovalPolicy;
use ade_lib::harness::Harness;
use ade_lib::models::{Effort, ModelId};
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use std::os::unix::fs::PermissionsExt;

/// Reads its sign-in once, at start, as pi 1.8.0 does.
const PI: &str = r#"#!/bin/bash
case "$*" in *"--provider unknown"*) echo 'Error: Unknown provider "unknown".' >&2; exit 1 ;; esac
if [ -e "$SIGN_IN" ]; then model='{"provider":"p","id":"m"}'; else model='{"provider":"unknown","id":"unknown"}'; fi
while IFS= read -r line; do
  id=$(sed -n 's/.*"id":"\([^"]*\)".*/\1/p' <<< "$line")
  case "$line" in
    *'"type":"get_state"'*) echo '{"id":"'$id'","type":"response","command":"get_state","success":true,"data":{"model":'$model'}}' ;;
    *'"type":"prompt"'*)
      case "$model" in
        *unknown*) echo '{"id":"'$id'","type":"response","command":"prompt","success":false,"error":"No API key found"}' ;;
        *) echo '{"id":"'$id'","type":"response","command":"prompt","success":true,"data":{"disposition":"handled"}}' ;;
      esac ;;
    *) echo '{"id":"'$id'","type":"response","command":"any","success":true,"data":{}}' ;;
  esac
done
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_task_started_signed_out_runs_once_pi_is_signed_in() {
    let root = std::env::temp_dir().join(format!("dray-signed-out-pi-{}", std::process::id()));
    let (bin, project, sign_in) = (root.join("bin"), root.join("project"), root.join("auth.json"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(bin.join("pi"), PI).unwrap();
    std::fs::set_permissions(bin.join("pi"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", root.join("home"));
    std::env::set_var("SIGN_IN", &sign_in);
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));

    let cwd = project.to_string_lossy().into_owned();
    let sink = Sink::new(|_, _| {});
    let id = "0193d1a0-0000-7000-8000-000000002398";
    let recorded = || async { ade_lib::store::get_session_index_item(id).await.unwrap().unwrap().model };

    // Each send on what the row names, as the composer's is.
    let mut model = ModelId::default();
    for (prompt, new) in [("one", true), ("two", false), ("three", false)] {
        if prompt == "three" {
            std::fs::write(&sign_in, "").unwrap();
        }
        let sent = manager()
            .send_msg(
                id, prompt, &[], &[], Harness::Pi, model, None::<Effort>, ApprovalPolicy::default(), false, &cwd,
                None, false, None, None, new, None, false, Some("title"), None, None, None, &sink,
            )
            .await;
        model = recorded().await;
        if prompt == "three" {
            sent.unwrap_or_else(|e| panic!("{prompt}: {e:#}"));
            assert_eq!(model, ModelId::new("p/m"));
        } else {
            let said = sent.err().unwrap().to_string();
            assert!(said.contains("No API key found"), "{prompt}: {said}");
            assert!(model.is_unset(), "{prompt} recorded {model}");
        }
    }

    std::fs::remove_dir_all(&root).ok();
}

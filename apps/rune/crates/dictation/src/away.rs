//! "Transcribe on" another server: `transcription/recorder.rs`'s half of it. The
//! microphone is this machine's either way, and the parked recording is handed
//! over the way a phone hands over its own.

use std::path::Path;

use dray_core::servers::{self, ServerInfo, ServerStatus};
use dray_core::transcription::TranscribeOutcome;
use ui_base::{error_text, json, Reply, Value};

use crate::engine::recordings;

/// The other servers, which a test stands in for.
pub(crate) trait Servers {
    fn list(&self) -> Vec<ServerInfo>;
    async fn invoke(&self, server: &str, cmd: &str, args: Value) -> Reply;
    async fn upload(&self, server: &str, path: &Path) -> Result<String, String>;
}

/// The app's own connections.
pub(crate) struct Core;

impl Servers for Core {
    fn list(&self) -> Vec<ServerInfo> {
        servers::list_servers()
    }

    async fn invoke(&self, server: &str, cmd: &str, args: Value) -> Reply {
        servers::server_invoke(server.into(), cmd.into(), args, None).await
    }

    async fn upload(&self, server: &str, path: &Path) -> Result<String, String> {
        servers::upload_attachment(server.into(), path.to_string_lossy().into_owned(), "dictation".into()).await
    }
}

/// `picked` where it can be asked now. `None`, this machine, is also the answer
/// for one that is gone, offline, unable to transcribe or a Cloud machine, so the
/// mic never points somewhere Settings does not list.
pub(crate) fn reachable(on: &impl Servers, picked: Option<String>) -> Option<String> {
    let able = |s: &ServerInfo| s.status == ServerStatus::Connected && s.transcription && !s.cloud;
    picked.filter(|id| on.list().iter().any(|s| s.id == *id && able(s)))
}

fn name(on: &impl Servers, server: &str) -> String {
    let named = on.list().into_iter().find(|s| s.id == server).map(|s| s.name);
    named.unwrap_or_else(|| server.into())
}

/// Whether `server` has a model ready, asked as a press starts so a missing one
/// opens Settings before the reader talks. `None` is a server too old to say,
/// which is left to answer the upload itself.
pub(crate) async fn ready(on: &impl Servers, server: &str) -> Result<Option<bool>, String> {
    match on.invoke(server, "transcription_status", Value::Null).await {
        Ok(status) => Ok(Some(status["ready"] == true && status["unsupported"].is_null())),
        Err(e) if e.as_str().is_some_and(|e| e.starts_with("unknown command")) => Ok(None),
        Err(e) => {
            let why = e.as_str().unwrap_or("it did not answer");
            Err(format!("Transcription runs on {}: {why}", name(on, server)))
        }
    }
}

/// Hands the parked recording to `server` and reads its answer back.
///
/// The file here stays the copy that matters. A failure names it rather than the
/// server's, so a retry sends it again, to whichever machine is picked by then.
pub(crate) async fn transcribe(on: &impl Servers, server: &str, saved: Option<&Path>) -> TranscribeOutcome {
    let Some(saved) = saved else {
        return TranscribeOutcome::Failed {
            message: "the recording could not be saved to send it".into(),
            audio_path: None,
        };
    };
    let kept = saved.to_string_lossy().into_owned();
    let failed = |message| TranscribeOutcome::Failed {
        message,
        audio_path: Some(kept.clone()),
    };
    let name = name(on, server);
    let uploaded = match on.upload(server, saved).await {
        Ok(path) => path,
        Err(e) => return failed(e),
    };
    let args = json!({ "path": uploaded, "via": "app" });
    let answer = match on.invoke(server, "transcribe_upload", args).await {
        Ok(answer) => answer,
        Err(e) => return failed(format!("{name}: {}", error_text(&e))),
    };
    match serde_json::from_value(answer) {
        Ok(TranscribeOutcome::Text(text) | TranscribeOutcome::TextKept { text, .. }) => {
            TranscribeOutcome::TextKept { text, audio_path: kept }
        }
        Ok(outcome @ (TranscribeOutcome::Empty | TranscribeOutcome::NoAudio)) => {
            recordings::discard(saved).await;
            outcome
        }
        Ok(TranscribeOutcome::NeedsModel { .. }) => TranscribeOutcome::NeedsModel { audio_path: Some(kept) },
        Ok(TranscribeOutcome::Failed { message, .. }) => failed(format!("{name}: {message}")),
        Err(e) => failed(format!("{name} answered in a shape this app cannot read: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ui_base::servers::fixture::server;

    use super::*;

    /// `box`, answering each command from `said` and an upload with its own path.
    struct Far {
        info: Value,
        said: Vec<(&'static str, Reply)>,
        asked: Mutex<Vec<(String, Value)>>,
    }

    fn far(info: Value, said: &[(&'static str, Reply)]) -> Far {
        Far {
            info,
            said: said.to_vec(),
            asked: Mutex::default(),
        }
    }

    impl Servers for Far {
        fn list(&self) -> Vec<ServerInfo> {
            let mut info = json!({ "name": "Build box", "transcription": true });
            let (Some(into), Some(more)) = (info.as_object_mut(), self.info.as_object()) else {
                unreachable!()
            };
            into.extend(more.clone());
            vec![server("box", info)]
        }

        async fn invoke(&self, _: &str, cmd: &str, args: Value) -> Reply {
            self.asked.lock().unwrap().push((cmd.into(), args));
            let said = self.said.iter().find(|(known, _)| *known == cmd);
            said.expect("an answer").1.clone()
        }

        async fn upload(&self, server: &str, _: &Path) -> Result<String, String> {
            Ok(format!("/{server}/attachments/dictation/a.wav"))
        }
    }

    fn picked(info: Value) -> Option<String> {
        reachable(&far(info, &[]), Some("box".into()))
    }

    #[test]
    fn only_a_server_that_can_transcribe_now_is_sent_to() {
        assert_eq!(picked(json!({})).as_deref(), Some("box"));
        assert_eq!(picked(json!({ "status": "disconnected" })), None);
        assert_eq!(picked(json!({ "transcription": false })), None);
        assert_eq!(picked(json!({ "cloud": true })), None);
        assert_eq!(reachable(&far(json!({}), &[]), Some("gone".into())), None);
        assert_eq!(reachable(&far(json!({}), &[]), None), None);
    }

    #[tokio::test]
    async fn a_press_asks_whether_its_model_is_ready() {
        let says = |reply: Reply| far(json!({}), &[("transcription_status", reply)]);
        assert_eq!(ready(&says(Ok(json!({ "ready": true }))), "box").await, Ok(Some(true)));
        assert_eq!(
            ready(&says(Ok(json!({ "ready": false }))), "box").await,
            Ok(Some(false))
        );
        let old_cpu = json!({ "ready": true, "unsupported": "no AVX2" });
        assert_eq!(ready(&says(Ok(old_cpu)), "box").await, Ok(Some(false)));
        let too_old = says(Err(json!("unknown command: transcription_status")));
        assert_eq!(ready(&too_old, "box").await, Ok(None));
        let refused = says(Err(json!("the disk is full")));
        assert_eq!(
            ready(&refused, "box").await,
            Err("Transcription runs on Build box: the disk is full".into())
        );
    }

    /// What `box` answering `reply` comes to, and whether the recording is still here.
    async fn sent(reply: Reply) -> (TranscribeOutcome, String, bool) {
        let saved = recordings::save(&[0.1; 1_600]).await.expect("a recording");
        let on = far(json!({}), &[("transcribe_upload", reply)]);
        let outcome = transcribe(&on, "box", Some(&saved)).await;
        let asked = on.asked.lock().unwrap().clone();
        let args = json!({ "path": "/box/attachments/dictation/a.wav", "via": "app" });
        assert_eq!(asked, [("transcribe_upload".to_string(), args)]);
        let left = saved.exists();
        recordings::discard(&saved).await;
        (outcome, saved.to_string_lossy().into_owned(), left)
    }

    #[tokio::test]
    async fn words_keep_the_recording_here_for_their_draft() {
        let (outcome, audio_path, left) = sent(Ok(json!({ "kind": "text", "value": "hello" }))).await;
        let text = "hello".into();
        assert_eq!(outcome, TranscribeOutcome::TextKept { text, audio_path });
        assert!(left);
    }

    #[tokio::test]
    async fn an_empty_answer_is_a_verdict() {
        let (outcome, _, left) = sent(Ok(json!({ "kind": "empty" }))).await;
        assert_eq!((outcome, left), (TranscribeOutcome::Empty, false));
    }

    #[tokio::test]
    async fn a_failure_names_the_server_and_the_recording_here() {
        let failed = |message: &str, audio_path| TranscribeOutcome::Failed {
            message: message.into(),
            audio_path: Some(audio_path),
        };
        let theirs = json!({ "kind": "failed", "value": { "message": "no memory", "audioPath": "/box/a.wav" } });
        let (outcome, here, left) = sent(Ok(theirs)).await;
        assert_eq!(outcome, failed("Build box: no memory", here));
        assert!(left);
        let (outcome, here, _) = sent(Err(json!("the connection dropped"))).await;
        assert_eq!(outcome, failed("Build box: the connection dropped", here));
        let needs = json!({ "kind": "needsModel", "value": { "audioPath": null } });
        let (outcome, here, _) = sent(Ok(needs)).await;
        let audio_path = Some(here);
        assert_eq!(outcome, TranscribeOutcome::NeedsModel { audio_path });
    }
}

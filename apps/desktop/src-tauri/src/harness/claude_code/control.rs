//! The lines this app writes *out* on the CLI's control channel.
//!
//! The mirror of [`parser`](super::parser), which models the lines coming back:
//! one enum tagged on `subtype`, so adding a control the CLI supports is adding
//! a variant, and the envelope around it is written in exactly one place.
//!
//! Worth typing even though nothing here can fail to serialize, because a
//! wrongly shaped request is not reported. The CLI answers what it recognizes
//! and stays quiet otherwise, so a drifted envelope presents as a control that
//! silently stopped working — the same failure mode a malformed
//! [`control_response`](super::permissions) has in the other direction.

use serde::Serialize;
use uuid::Uuid;

/// A control the CLI can apply to a running child.
///
/// Only the subtypes this app sends. `set_effort` is deliberately absent: the
/// CLI has no such subtype, and an `effort` field on `set_model` is accepted and
/// ignored — so changing effort means respawning, not sending anything here.
#[derive(Debug, Serialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum ControlRequest<'a> {
    SetModel {
        model: &'a str,
    },
    SetPermissionMode {
        mode: &'a str,
    },
    Interrupt,
    /// Stops one background task by the id `background_tasks_changed` and the
    /// task lifecycle events carry.
    ///
    /// Not what `Interrupt` does, and the gap is why this exists: an interrupt
    /// stops a turn and leaves every running task alone, so the subagent
    /// panel's per-task stop has no other way to end one.
    /// Verified against v2.1.232 on both task types — the reply is `{}` and the
    /// set republishes empty within the same millisecond. `not_found` and
    /// `not_running` also answer success, so a second click cannot error.
    StopTask {
        task_id: &'a str,
    },
    /// Writes the CLI's `flagSettings` layer — the same one `--settings` fills
    /// at spawn — on a child already running.
    ///
    /// The one live control here that is not a `set_*`: the CLI takes a whole
    /// settings object rather than a named field, so what it can move is
    /// whatever that layer holds. Only `fastMode` is sent, because only
    /// `fastMode` is a thing this app offers; the CLI replaces the layer it is
    /// given, so a second key added later has to go in the *same* request
    /// rather than a second one after it.
    ///
    /// Verified against v2.1.270 both ways — `true` moves an `off` child to
    /// `fast_mode_state: "on"` and `false` moves it back to `off` with
    /// `sdk_opt_in_required` beside it, each reported on the next `init` and
    /// `result`, and each acked with `{"subtype": "success"}`.
    ApplyFlagSettings {
        settings: FlagSettings,
    },
    /// Stops or restarts `prompt_suggestion` lines on a child spawned with
    /// `--prompt-suggestions`. Measured on v2.1.332: acked and ignored, the
    /// pause sitting behind a flag of the CLI's own, so the switch going off
    /// also replaces such a child at its next idle send. Sent anyway, since a
    /// CLI that honours it stops asking at once rather than a send later.
    SetPromptSuggestionsPaused {
        paused: bool,
    },
    /// Asked of a throwaway child rather than a session's, and answered without
    /// a model call. See [`commands`](super::commands).
    Initialize,
}

/// The `flagSettings` layer, as both `--settings` and
/// [`ControlRequest::ApplyFlagSettings`] spell it.
///
/// **`fastMode` is the SDK's opt-in and nothing else turns it on.** A child
/// spawned without it reports `fast_mode_state: "off"` with
/// `fast_mode_disabled_reason: "sdk_opt_in_required"` however the reader's own
/// settings files are written — the CLI refuses fast mode to an SDK session
/// that has not asked — so this is not a convenience over `~/.claude/settings`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlagSettings {
    pub fast_mode: bool,
    /// Set on the child's own environment, which its tools inherit. A spare
    /// learns its `DRAY_SESSION_ID` here, having been spawned before the id
    /// existed. Verified against v2.1.332: the CLI writes these into its
    /// process env, so a later layer without them keeps them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::BTreeMap<String, String>>,
}

impl FlagSettings {
    /// The layer with fast mode alone, which is all a session ever moves.
    pub fn fast(fast_mode: bool) -> Self {
        Self { fast_mode, env: None }
    }

    /// What `--settings` takes: the layer as one JSON argument.
    ///
    /// Infallible in practice — a struct of bools cannot fail to serialize —
    /// and an empty string would be refused by the CLI rather than silently
    /// ignored, so the fallback is loud enough.
    pub fn as_arg(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// A [`ControlRequest`] in the envelope the CLI reads it from. The struct's own
/// name is the `type` tag, so the constant is spelled once.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename = "control_request")]
pub struct ControlLine<'a> {
    /// The reply carries this back, and matching on it is the only way to tell
    /// our own answer from everything else on the stream — so it is public.
    pub request_id: String,
    request: ControlRequest<'a>,
}

impl<'a> ControlLine<'a> {
    pub fn new(request: ControlRequest<'a>) -> Self {
        Self {
            request_id: Uuid::now_v7().to_string(),
            request,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Pins the shape against what the CLI was verified to accept. A struct
    /// variant flattens into the envelope's `request`; a unit variant is the
    /// `subtype` alone.
    #[test]
    fn wraps_a_request_in_the_envelope_the_cli_reads() {
        let line = ControlLine::new(ControlRequest::SetModel { model: "opus" });
        let value = serde_json::to_value(&line).unwrap();

        assert_eq!(value["type"], "control_request");
        assert_eq!(value["request_id"], line.request_id);
        assert_eq!(
            value["request"],
            json!({"subtype": "set_model", "model": "opus"})
        );
    }

    /// Pins the field name against the capture. `task_id`, not the
    /// `tool_use_id` the subagent envelope is keyed by — the CLI answers
    /// success for an id it doesn't hold, so sending the wrong one looks like
    /// a stop that silently did nothing.
    #[test]
    fn stop_task_names_the_task_not_its_spawning_call() {
        let line = ControlLine::new(ControlRequest::StopTask { task_id: "bhkk97xab" });
        let value = serde_json::to_value(&line).unwrap();

        assert_eq!(
            value["request"],
            json!({"subtype": "stop_task", "task_id": "bhkk97xab"})
        );
    }

    /// Pins the camelCase key and the nesting. The CLI answers what it
    /// recognizes and stays quiet otherwise, so `fast_mode` here would present
    /// as a switch that acks and changes nothing.
    #[test]
    fn flag_settings_ride_the_request_as_one_object() {
        let line = ControlLine::new(ControlRequest::ApplyFlagSettings {
            settings: FlagSettings::fast(true),
        });

        assert_eq!(
            serde_json::to_value(&line).unwrap()["request"],
            json!({"subtype": "apply_flag_settings", "settings": {"fastMode": true}})
        );
    }

    /// `--settings` takes the same layer, so the two routes cannot drift.
    /// A spare's session id rides the layer's `env`, which a fast-only layer
    /// leaves out rather than sending empty.
    #[test]
    fn flag_settings_carry_env_only_when_given() {
        let env = std::collections::BTreeMap::from([("DRAY_SESSION_ID".to_string(), "s1".to_string())]);
        let line = ControlLine::new(ControlRequest::ApplyFlagSettings {
            settings: FlagSettings { fast_mode: false, env: Some(env) },
        });

        assert_eq!(
            serde_json::to_value(&line).unwrap()["request"],
            json!({"subtype": "apply_flag_settings", "settings": {"fastMode": false, "env": {"DRAY_SESSION_ID": "s1"}}})
        );
    }

    #[test]
    fn the_spawn_flag_spells_it_the_same_way() {
        assert_eq!(
            FlagSettings::fast(false).as_arg(),
            r#"{"fastMode":false}"#
        );
    }

    #[test]
    fn a_request_with_no_arguments_carries_its_subtype_alone() {
        let value = serde_json::to_value(ControlLine::new(ControlRequest::Interrupt)).unwrap();

        assert_eq!(value["request"], json!({"subtype": "interrupt"}));
    }
}

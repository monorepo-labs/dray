# dictation

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Local voice to text: the mic controls in the composer and the Transcription settings tab.
**Commands and events.** All in `APP_COMMANDS`; a server id routes the model ones to that server: `transcription_status`, `download_transcription_model`, `cancel_transcription_download`, `delete_transcription_model`, `select_transcription_model` (app); `select_transcription_device`, `set_transcription_mute`, `set_transcribe_on`, `start_transcription`, `transcription_level`, `stop_transcription`, `retry_transcription`, `discard_recording`, `cancel_transcription` (app). Events `transcription_download_progress`, `transcription_changed`, `transcription_interrupted`. The Rust engine and recorder are the Tauri app's (`src-tauri/src/transcription`), so Rune has to reuse them.
**Needs.** composer (draft append, focus, card overlay); settings (tab frame, ConfirmOrKeep); browser (`AgentBeam`); kit; servers list.
**Cases to match.**
- Controls row 28px. Idle: ghost round mic, tooltip "Dictate" plus ⌘D (⌘ only, never ⌃D).
- Recording: pulsing 8px red dot (1.4s), m:ss timer, ghost X "Discard", filled check "Stop and transcribe".
- First Esc or X press arms a red "Discard [Esc]" pill for 3s; second throws away.
- Transcribing: the same filled circle with a spinner, not dimmed.
- After success: ghost "Transcribe again" beside the mic; it replaces the old words in the draft, or appends if edited away.
- After failure with saved audio: "Show the recording", filled retry, mic.
- No model or a `needsModel` answer opens Settings on Transcription.
- Messages: mic permission; no audio (different text per OS); "Nothing was said."; "Transcription failed: …" (or "…could not be saved"); "No words heard this time. The words from before stay."
- The target draft is pinned at start; switching sessions does not cancel. Focus returns only if still on that session.
- One recording app-wide; a second start is guarded.
- Sounds: start after refusals pass; stop only when words land; volume 0.35; cancel silent.
- Sleep interrupts and stops the recording.
- Emptying or sending the draft discards the kept recording.
- Level polled every 50ms; -50dB maps to 0, -15dB to 1.
- Beam on the card's bottom edge: centred, brightness/width/height follow level with fast attack and slow release, fades out, costs nothing when idle. **Not matched** on the new task page, where it is behind the whole page. See PARTS.md.
- Settings states: "Reading transcription settings…", "Could not read transcription settings: …".
- "Transcribe on" only with a server: rows with laptop/server icon and state line; more than 3 servers becomes a menu. Unable machines are disabled.
- State lines: "Reading…", "No model picked", "No model downloaded", model name, "Update Dray on X to manage its models here".
- Models heading has a machine menu when there is more than one.
- Model row min 48px: icon tile (check if selected), name, green "Recommended", languages · size (GB past 1000MB), speed and accuracy bars 40x4px.
- A language count is a dotted link to Hugging Face; named languages are not.
- Only an installed, unselected row is clickable (Enter/Space too); radiogroup semantics.
- Downloading: bar in place of the description, percent, X to cancel.
- Delete confirms inside the row (confirm/keep); one question at a time; buttons never also select.
- Input card: microphone menu with "System default" ("No microphone was found."), "Mute while recording" switch (default on).
- Footnotes: audio stays on this computer (or downloads to the server); mic is always this machine's; muting note.
**Snapshots.**
- Composer idle, recording, armed discard, transcribing.
- Failed with saved audio.
- Settings: nothing installed, one selected plus one downloading, delete confirm.
- Settings with two servers, one unable.
**Hard in a native toolkit.** The beam (a third-party CSS effect). The audio side is already Rust.

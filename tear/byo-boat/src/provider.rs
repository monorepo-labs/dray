//! The app's own in-memory provider fake, included by path so the models run
//! against exactly what the app's contract test does.

#[allow(dead_code)]
#[path = "../../../apps/desktop/src-tauri/src/byo_boat/fakes.rs"]
pub mod fakes;

/// What `fakes.rs` reaches for as `super::e2b::frame`: the Connect envelope
/// E2B's envd answers in. The app's `e2b` module is private to its crate, so
/// the fake gets this copy of the five-byte header and nothing else.
pub mod e2b {
    pub fn frame(message: &serde_json::Value) -> Vec<u8> {
        let body = serde_json::to_vec(message).unwrap_or_default();
        let mut out = Vec::with_capacity(body.len() + 5);
        out.push(0);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }
}

//! Prompts waiting on the running turn (`lib/queueRows.ts`).

use dray_core::attachments::Attachment;
use dray_core::session::QueuedMessage;

/// A held prompt and the files its row draws.
#[derive(Clone, Debug)]
pub struct Queued {
    pub message: QueuedMessage,
    pub attachments: Vec<Attachment>,
}

/// The server's queue as rows. One already drawn is kept whole; `read`
/// describes the files of the rest by the server's paths, and `local` names
/// each as this app should: the file here where this app uploaded it.
pub fn rows(
    drawn: &[Queued],
    queued: Vec<QueuedMessage>,
    read: &[Attachment],
    local: impl Fn(&str) -> String,
) -> Vec<Queued> {
    queued
        .into_iter()
        .map(|message| {
            if let Some(held) = drawn.iter().find(|q| q.message.id == message.id) {
                return held.clone();
            }
            let attachments = read
                .iter()
                .filter(|a| message.attachment_paths.contains(&a.path))
                .map(|a| Attachment {
                    path: local(&a.path),
                    ..a.clone()
                })
                .collect();
            Queued { message, attachments }
        })
        .collect()
}

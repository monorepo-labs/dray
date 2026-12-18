//! omp's protocol v2 framing: an object too large for one stdout line arrives
//! as a run of `rpc_chunk` lines, each a base64 slice of its UTF-8 JSON.
//!
//! Negotiated rather than assumed, because v1 answers an oversized response
//! with an error and elides fields of an oversized event, and a long `read`
//! result or a big `agent_end` reaches that size in an ordinary session.

use base64::Engine;
use serde::Deserialize;

/// The reassembly ceiling omp advertises on its `ready` line. A run past it
/// is refused rather than buffered.
const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chunk {
    chunk_id: String,
    index: usize,
    count: usize,
    byte_length: usize,
    data: String,
}

/// One run being put back together.
struct Run {
    id: String,
    count: usize,
    byte_length: usize,
    bytes: Vec<u8>,
    next: usize,
}

/// What one stdout line amounts to.
#[derive(Debug, PartialEq)]
pub enum Framed {
    /// A whole object, read as it came or put back together.
    Line(String),
    /// A chunk in the middle of a run: nothing to read yet.
    Partial,
    /// A run that broke the rules: interleaved, out of order, oversized or
    /// not UTF-8. Dropped whole, with the reason.
    Broken(String),
}

/// Puts chunk runs back together, one at a time: omp never interleaves them.
#[derive(Default)]
pub struct Chunks {
    run: Option<Run>,
}

impl Chunks {
    /// Reads one stdout line. A line that is not a chunk passes straight
    /// through, and also ends a run it interrupts, which is reported broken.
    pub fn feed(&mut self, line: &str) -> Framed {
        if !line.contains("\"rpc_chunk\"") {
            return match self.run.take() {
                Some(run) => {
                    // The interrupted run is lost, but this line is whole and
                    // still worth reading. Reported, then read.
                    eprintln!("[omp] chunk run {} cut off after {} of {}", run.id, run.next, run.count);
                    Framed::Line(line.to_string())
                }
                None => Framed::Line(line.to_string()),
            };
        }

        let chunk = match serde_json::from_str::<serde_json::Value>(line) {
            Ok(value) if value["type"] == "rpc_chunk" => match serde_json::from_value::<Chunk>(value) {
                Ok(chunk) => chunk,
                Err(error) => return self.fail(format!("unreadable chunk: {error}")),
            },
            // A line that merely mentions the word.
            _ => return Framed::Line(line.to_string()),
        };

        if chunk.byte_length > MAX_BYTES || chunk.count == 0 || chunk.index >= chunk.count {
            return self.fail(format!("chunk {} of {} for {} bytes", chunk.index, chunk.count, chunk.byte_length));
        }

        if chunk.index == 0 {
            if self.run.is_some() {
                return self.fail("a new chunk run started inside another".to_string());
            }
            self.run = Some(Run {
                id: chunk.chunk_id.clone(),
                count: chunk.count,
                byte_length: chunk.byte_length,
                bytes: Vec::with_capacity(chunk.byte_length),
                next: 0,
            });
        }

        let Some(run) = self.run.as_mut() else {
            return self.fail(format!("chunk {} arrived with no run open", chunk.index));
        };
        if run.id != chunk.chunk_id || run.count != chunk.count || run.next != chunk.index {
            return self.fail(format!("chunk {} of run {} out of order", chunk.index, chunk.chunk_id));
        }

        match base64::engine::general_purpose::STANDARD.decode(chunk.data.as_bytes()) {
            Ok(bytes) => run.bytes.extend_from_slice(&bytes),
            Err(error) => return self.fail(format!("chunk {} is not base64: {error}", chunk.index)),
        }
        run.next += 1;

        if run.bytes.len() > run.byte_length {
            return self.fail("a chunk run outgrew its declared length".to_string());
        }
        if run.next < run.count {
            return Framed::Partial;
        }

        let run = self.run.take().expect("checked above");
        if run.bytes.len() != run.byte_length {
            return Framed::Broken(format!("chunk run {} ended at {} of {} bytes", run.id, run.bytes.len(), run.byte_length));
        }
        match String::from_utf8(run.bytes) {
            Ok(text) => Framed::Line(text),
            Err(_) => Framed::Broken(format!("chunk run {} is not UTF-8", run.id)),
        }
    }

    fn fail(&mut self, reason: String) -> Framed {
        self.run = None;
        Framed::Broken(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chunks_of(text: &str, size: usize) -> Vec<String> {
        let bytes = text.as_bytes();
        let pieces: Vec<&[u8]> = bytes.chunks(size).collect();
        pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| {
                json!({
                    "type": "rpc_chunk",
                    "chunkId": "rpc-1",
                    "index": index,
                    "count": pieces.len(),
                    "byteLength": bytes.len(),
                    "data": base64::engine::general_purpose::STANDARD.encode(piece),
                })
                .to_string()
            })
            .collect()
    }

    #[test]
    fn a_run_reads_back_as_the_object_it_split() {
        let whole = json!({"type": "response", "id": "d2", "success": true, "data": {"text": "é…".repeat(50)}}).to_string();
        let mut chunks = Chunks::default();
        let lines = chunks_of(&whole, 17);
        for line in &lines[..lines.len() - 1] {
            assert_eq!(chunks.feed(line), Framed::Partial);
        }
        assert_eq!(chunks.feed(lines.last().unwrap()), Framed::Line(whole));
    }

    #[test]
    fn an_ordinary_line_passes_through() {
        let mut chunks = Chunks::default();
        let line = r#"{"type":"agent_start"}"#;
        assert_eq!(chunks.feed(line), Framed::Line(line.to_string()));
        let mentions = r#"{"type":"message_update","text":"rpc_chunk"}"#;
        assert_eq!(chunks.feed(mentions), Framed::Line(mentions.to_string()));
    }

    #[test]
    fn an_out_of_order_run_is_dropped_and_the_next_one_reads() {
        let whole = json!({"type": "response", "data": "x".repeat(40)}).to_string();
        let lines = chunks_of(&whole, 10);
        let mut chunks = Chunks::default();
        assert_eq!(chunks.feed(&lines[0]), Framed::Partial);
        assert!(matches!(chunks.feed(&lines[2]), Framed::Broken(_)));

        for line in &lines[..lines.len() - 1] {
            assert_eq!(chunks.feed(line), Framed::Partial);
        }
        assert_eq!(chunks.feed(lines.last().unwrap()), Framed::Line(whole));
    }
}

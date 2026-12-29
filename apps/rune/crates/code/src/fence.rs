//! Markdown fences in the diffs' colours (`lib/codePlugin.ts`).

use std::sync::Arc;

use rune::Span;

use crate::held::{self, Code};
use crate::look::CodeLook;

/// How long a fence still arriving must stop growing before it is coloured.
const SETTLE: f64 = 0.15;
/// Settled fences kept. Few: only the ones arriving now read them.
const SETTLED: usize = 8;

/// The colours of a fence, or of as much of it as is known yet.
#[derive(Clone, Debug, Default)]
pub struct FenceCode {
    code: Option<Arc<Code>>,
    /// Bytes of the text whose colours are final.
    upto: usize,
}

impl FenceCode {
    fn whole(code: Arc<Code>) -> FenceCode {
        FenceCode {
            upto: code.text.text.len(),
            code: Some(code),
        }
    }

    /// The coloured parts, for `rune::rich`. The rest is [`CodeLook::plain`].
    pub fn spans(&self, look: &CodeLook) -> Vec<Span> {
        let Some(code) = &self.code else { return Vec::new() };
        code.paint
            .on(0..self.upto)
            .map(|(run, ink)| look.inks.paint(run, ink))
            .collect()
    }
}

/// Colours a finished fence; `tag` is its info string. A long one is plain
/// until [`crate::version`] moves.
pub fn highlight_fence(tag: &str, code: &str) -> FenceCode {
    let code = held::fence(tag, code);
    if code.coloured {
        FenceCode::whole(code)
    } else {
        FenceCode::default()
    }
}

struct Settled {
    tag: String,
    code: Arc<Code>,
}

struct Pending {
    tag: String,
    code: String,
    due: f64,
}

/// The fences of a message still arriving.
///
/// An open fence grows on every delta, so colouring each length of it colours
/// the whole block over and over. Here one is coloured once it has stood still
/// for 150ms, and until then keeps the colours of its finished lines: each line
/// but the last is final, since a grammar's state only runs forward.
#[derive(Default)]
pub struct Fences {
    /// Newest first.
    settled: Vec<Settled>,
    pending: Vec<Pending>,
}

impl Fences {
    /// Notes a fence's text as it stands at `now`, in seconds. Call it as text
    /// arrives, then [`Fences::settle`] once [`Fences::due`].
    pub fn grew(&mut self, tag: &str, code: &str, now: f64) {
        let tag = tag.trim().to_lowercase();
        // A fence that ends inside another's line may read that line another way,
        // so it waits for colours of its own.
        let known = |held_tag: &str, held: &str| held_tag == tag && held.starts_with(code) && ends_a_line(held, code);
        if self.settled.iter().any(|s| known(&s.tag, &s.code.text.text))
            || self.pending.iter().any(|p| known(&p.tag, &p.code))
        {
            return;
        }
        // Text that starts with a waiting fence's is taken to be that fence grown.
        // Where it is another one, the first is read back as a prefix of it.
        if let Some(at) = self
            .pending
            .iter()
            .position(|p| p.tag == tag && code.starts_with(&p.code))
        {
            self.pending.remove(at);
        }
        self.pending.push(Pending {
            tag,
            code: code.into(),
            due: now + SETTLE,
        });
    }

    /// When [`Fences::settle`] next has something to do.
    pub fn due(&self) -> Option<f64> {
        self.pending.iter().map(|p| p.due).min_by(f64::total_cmp)
    }

    /// Colours what has stood still. Says whether anything changed.
    pub fn settle(&mut self, now: f64) -> bool {
        let before = self.pending.len();
        let settled = &mut self.settled;
        self.pending.retain_mut(|p| {
            if p.due > now {
                return true;
            }
            let code = held::fence(&p.tag, &p.code);
            if !code.coloured {
                p.due = now + SETTLE;
                return true;
            }
            settled.insert(
                0,
                Settled {
                    tag: p.tag.clone(),
                    code,
                },
            );
            settled.truncate(SETTLED);
            false
        });
        self.pending.len() != before
    }

    /// The colours known for a fence whose text is now `code`.
    pub fn colours(&self, tag: &str, code: &str) -> FenceCode {
        let tag = tag.trim().to_lowercase();
        let mut of_tag = self.settled.iter().filter(|s| s.tag == tag);
        let longer = of_tag.clone().filter(|s| s.code.text.text.starts_with(code));
        let whole = longer.clone().find(|s| ends_a_line(&s.code.text.text, code));
        if let Some(s) = whole {
            return FenceCode {
                code: Some(s.code.clone()),
                upto: code.len(),
            };
        }
        if let Some(s) = longer.clone().next() {
            return FenceCode {
                code: Some(s.code.clone()),
                upto: last_line(code),
            };
        }
        match of_tag.find(|s| code.starts_with(&s.code.text.text)) {
            Some(s) => FenceCode {
                code: Some(s.code.clone()),
                upto: last_line(&s.code.text.text),
            },
            None => FenceCode::default(),
        }
    }
}

/// Whether `code`, which `longer` starts with, stops where a line of it does.
fn ends_a_line(longer: &str, code: &str) -> bool {
    matches!(longer.as_bytes().get(code.len()), None | Some(b'\n'))
}

/// Where the last line of `code` starts.
fn last_line(code: &str) -> usize {
    code.rfind('\n').map_or(0, |at| at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The coloured part of `code`.
    fn known<'a>(fences: &Fences, code: &'a str) -> &'a str {
        &code[..fences.colours("ts", code).upto]
    }

    #[test]
    fn colours_a_growing_block_once_after_it_stops_growing() {
        let mut fences = Fences::default();
        let (mut code, mut now) = (String::new(), 0.0);
        for piece in ["const a", " = 1;\n", "const b", " = 2;\n", "const c"] {
            code += piece;
            fences.grew("ts", &code, now);
            assert_eq!(known(&fences, &code), "");
            now += 0.05;
            assert!(!fences.settle(now));
        }
        assert_eq!(fences.pending.len(), 1);
        assert!(fences.due().is_some_and(|due| due > now));

        assert!(fences.settle(now + 0.2));
        assert_eq!(fences.settled.len(), 1);
        assert_eq!(known(&fences, &code), code);
        assert_eq!(fences.due(), None);
        fences.grew("ts", &code, now + 0.3);
        assert_eq!(fences.due(), None);
    }

    #[test]
    fn keeps_a_settled_prefixs_finished_lines_coloured_as_it_grows_past_it() {
        let mut fences = Fences::default();
        fences.grew("ts", "a\nb", 0.0);
        fences.settle(0.2);
        // `b` may have been part of a line, so only `a` is final.
        fences.grew("ts", "a\nbc\nd", 0.3);
        assert_eq!(known(&fences, "a\nbc\nd"), "a\n");
    }

    #[test]
    fn still_answers_a_fence_whose_text_a_later_one_starts_with() {
        let mut fences = Fences::default();
        for now in [0.0, 0.1] {
            fences.grew("ts", "npm i", now);
            fences.grew("ts", "npm i\nnpm run dev", now);
        }
        assert_eq!(fences.pending.len(), 1);
        fences.settle(0.2);
        assert_eq!(fences.settled.len(), 1);
        assert_eq!(known(&fences, "npm i"), "npm i");
        assert_eq!(known(&fences, "npm i\nnpm run dev"), "npm i\nnpm run dev");
        assert_eq!(known(&fences, "npm i\nnpm"), "npm i\n", "part of a line is not one");
    }

    #[test]
    fn a_fence_that_ends_inside_a_line_of_another_gets_its_own_colours() {
        let mut fences = Fences::default();
        fences.grew("ts", "a\nbc", 0.0);
        fences.settle(0.2);
        fences.grew("ts", "a\nb", 0.3);
        assert_eq!(known(&fences, "a\nb"), "a\n");
        assert!(fences.settle(0.5));
        assert_eq!(known(&fences, "a\nb"), "a\nb");
        assert_eq!(known(&fences, "a\nbc"), "a\nbc");
    }

    #[test]
    fn only_the_newest_are_kept() {
        let mut fences = Fences::default();
        for n in 0..12 {
            fences.grew("ts", &format!("{n:02};"), 0.0);
        }
        fences.settle(1.0);
        assert_eq!(fences.settled.len(), SETTLED);
    }
}

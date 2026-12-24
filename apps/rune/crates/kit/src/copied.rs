/// How long a copy button shows its check.
const COPIED_SECS: f64 = 1.6;

/// `useCopied`: what went onto the clipboard last, for as long as it is
/// confirmed. Held as a mark rather than a flag, so a button reused for another
/// session asks whether *its* text is the copied one.
///
/// Copy with `app.copy(…)`, which sets this once the write lands and clears it
/// when its time is up.
#[derive(Clone, Debug)]
pub struct Copied<T = String> {
    mark: Option<T>,
    turn: u64,
    secs: f64,
}

impl<T> Default for Copied<T> {
    fn default() -> Self {
        Copied::lasting(COPIED_SECS)
    }
}

impl<T: PartialEq> Copied<T> {
    /// Whether `mark` is what was just copied.
    pub fn is(&self, mark: &T) -> bool {
        self.mark.as_ref() == Some(mark)
    }
}

impl<T> Copied<T> {
    /// One whose check shows for `secs`, where 1.6 is not what React passes.
    pub fn lasting(secs: f64) -> Copied<T> {
        Copied {
            mark: None,
            turn: 0,
            secs,
        }
    }

    /// How long its check shows.
    pub fn secs(&self) -> f64 {
        self.secs
    }

    /// What was just copied, if anything.
    pub fn get(&self) -> Option<&T> {
        self.mark.as_ref()
    }

    /// Confirms `mark`. Answers the turn that [`Copied::clear`] wants back.
    pub fn set(&mut self, mark: T) -> u64 {
        self.mark = Some(mark);
        self.turn += 1;
        self.turn
    }

    /// Ends the confirmation, unless something has been copied since `turn`.
    pub fn clear(&mut self, turn: u64) {
        if self.turn == turn {
            self.mark = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_only_what_was_copied() {
        let mut copied = Copied::default();
        copied.set("a".to_string());
        assert!(copied.is(&"a".into()) && !copied.is(&"b".into()));
    }

    #[test]
    fn copying_again_starts_its_time_over() {
        let mut copied = Copied::default();
        let first = copied.set(1);
        let second = copied.set(2);
        copied.clear(first);
        assert_eq!(copied.get(), Some(&2));
        copied.clear(second);
        assert_eq!(copied.get(), None);
    }
}

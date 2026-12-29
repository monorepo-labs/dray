/// `setInterval`, for a reader that is handed the time instead of keeping one:
/// it starts over whenever what it was set for changes.
#[derive(Default)]
pub(crate) struct Every {
    set_for: String,
    gap: i64,
    due: Option<i64>,
}

impl Every {
    /// An empty `set_for` stops it.
    pub fn set(&mut self, set_for: String, gap: i64, now: i64) {
        if self.set_for == set_for && self.gap == gap {
            return;
        }
        self.due = (!set_for.is_empty()).then_some(now + gap);
        (self.set_for, self.gap) = (set_for, gap);
    }

    /// Whether a turn of it has come. Turns missed while asleep are one.
    pub fn fired(&mut self, now: i64) -> bool {
        let fired = self.due.is_some_and(|due| due <= now);
        if fired {
            self.due = Some(now + self.gap);
        }
        fired
    }

    pub fn due(&self) -> Option<i64> {
        self.due
    }
}

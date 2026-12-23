//! How often things go wrong, by kind and by nothing else: no person, server
//! or tool is ever counted against one.

use std::{collections::BTreeMap, sync::Mutex};

#[derive(Default)]
pub struct Health(Mutex<BTreeMap<&'static str, u64>>);

impl Health {
    pub fn count(&self, kind: &'static str) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()).entry(kind).or_default() += 1;
    }

    /// The counts since last asked, as one line, or none where nothing failed.
    pub fn take(&self) -> Option<String> {
        let counts = std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()));
        (!counts.is_empty()).then(|| counts.iter().map(|(kind, n)| format!("{kind}={n}")).collect::<Vec<_>>().join(" "))
    }
}

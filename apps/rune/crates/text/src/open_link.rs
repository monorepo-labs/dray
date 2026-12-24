//! Where a link goes (`lib/openLink.ts`). React keeps an opener in a module
//! slot; here a handler asks this and carries the answer out itself.

/// A link to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkOpen {
    pub url: String,
    /// The system browser rather than the task's own.
    pub external: bool,
    /// The machine that printed the link, where it is not the selected task's:
    /// a loopback address is forwarded off that one.
    pub from: Option<String>,
}

/// A click opens the link in Dray's browser; `held`, ⌘ or Ctrl down, leaves for
/// the system one.
pub fn open_link(url: impl Into<String>, held: bool, from: Option<String>) -> LinkOpen {
    LinkOpen {
        url: url.into(),
        external: held,
        from,
    }
}

/// Always the system browser, for a surface no task's browser sits beside.
pub fn open_link_outside(url: impl Into<String>, from: Option<String>) -> LinkOpen {
    open_link(url, true, from)
}

/// The link waiting on the reader's answer in the link dialog. Nothing raises
/// it today, as in React: `ask` is its way back in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkQuestion(Option<String>);

impl LinkQuestion {
    /// Puts the question to the reader: in Dray or outside.
    pub fn ask(&mut self, url: impl Into<String>) {
        self.0 = Some(url.into());
    }

    /// The link being asked about, while the dialog is up.
    pub fn pending(&self) -> Option<&str> {
        self.0.as_deref()
    }

    /// The dialog's answer, which shuts it.
    pub fn resolve(&mut self, external: bool) -> Option<LinkOpen> {
        // React opens nothing for an empty address.
        let url = self.0.take().filter(|url| !url.is_empty())?;
        Some(open_link(url, external, None))
    }

    /// Shuts the dialog and opens nothing.
    pub fn dismiss(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests;

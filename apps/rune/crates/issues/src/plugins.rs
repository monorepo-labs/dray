//! What each tracker is called and can do (`lib/trackerPlugins.ts`). The
//! built-in three answer here too, so no caller asks which kind it holds.

use dray_core::issues::{IssueScope, IssueTracker};

use crate::model::{TrackerPlugin, tracker_id};

/// The plugins installed on the server. `None` until the first read lands,
/// which is not the same as none installed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plugins(pub(crate) Option<Vec<TrackerPlugin>>);

impl Plugins {
    pub(crate) fn read(&self) -> bool {
        self.0.is_some()
    }

    /// Every one installed, in the server's order.
    pub fn all(&self) -> &[TrackerPlugin] {
        self.0.as_deref().unwrap_or_default()
    }

    pub fn get(&self, tracker: IssueTracker) -> Option<&TrackerPlugin> {
        self.all().iter().find(|p| p.id == tracker_id(tracker))
    }

    /// What a reader calls it.
    pub fn name(&self, tracker: IssueTracker) -> &str {
        match tracker {
            IssueTracker::Linear => "Linear",
            IssueTracker::Github => "GitHub",
            IssueTracker::Gitlab => "GitLab",
            IssueTracker::Plugin(id) => self.get(tracker).map_or(id, |p| &p.name),
        }
    }

    /// Whether issues there have a priority a reader can set. GitHub's have none.
    pub fn has_priority(&self, tracker: IssueTracker) -> bool {
        tracker == IssueTracker::Linear || self.offers(tracker, "priority")
    }

    pub fn can_create(&self, tracker: IssueTracker) -> bool {
        !is_plugin(tracker) || self.offers(tracker, "create")
    }

    pub fn can_comment(&self, tracker: IssueTracker) -> bool {
        !is_plugin(tracker) || self.offers(tracker, "comment")
    }

    fn offers(&self, tracker: IssueTracker, command: &str) -> bool {
        self.get(tracker)
            .is_some_and(|p| p.commands.iter().any(|c| c == command))
    }

    /// The chips a plugin's list offers, the first of them its default.
    pub fn scopes(&self, tracker: IssueTracker) -> Vec<(IssueScope, &'static str)> {
        let own = self.get(tracker).map(|p| p.scopes.as_slice());
        own.unwrap_or(&[IssueScope::Assigned, IssueScope::All])
            .iter()
            .map(|&s| (s, scope_label(s)))
            .collect()
    }

    /// What a plugin's list opens on.
    pub(crate) fn first_scope(&self, tracker: IssueTracker) -> IssueScope {
        self.scopes(tracker).first().map(|s| s.0).unwrap_or_default()
    }

    /// `jira:WEB-12` out of a token, where that plugin is installed.
    pub fn parse_address(&self, text: &str) -> Option<String> {
        let (id, rest) = text.split_once(':')?;
        let id_ok = (2..=32).contains(&id.len())
            && id.starts_with(|c: char| c.is_ascii_alphabetic())
            && id.bytes().all(|b| b.is_ascii_alphanumeric());
        if !id_ok {
            return None;
        }
        let end = rest.find(|c| !in_key(c)).unwrap_or(rest.len());
        // `localhost:8929/group/project#12` is a path, not a key.
        if rest[end..].starts_with(['/', '#', ':', '@']) {
            return None;
        }
        let id = id.to_ascii_lowercase();
        let key = rest[..end].trim_end_matches(['.', '_', '-']);
        let key_ok = key.len() <= 64 && key.starts_with(|c: char| c.is_ascii_alphanumeric());
        let installed = self.all().iter().any(|p| p.id == id);
        (key_ok && installed).then(|| format!("{id}:{key}"))
    }
}

/// One scope's chip.
pub fn scope_label(scope: IssueScope) -> &'static str {
    match scope {
        IssueScope::Assigned => "Assigned to me",
        IssueScope::Created => "Created",
        IssueScope::All => "All",
        IssueScope::Involved => "Involves me",
    }
}

pub fn is_plugin(tracker: IssueTracker) -> bool {
    matches!(tracker, IssueTracker::Plugin(_))
}

/// Whether issues there are open or closed and nothing between, so a list of
/// them is one or the other rather than groups by status.
pub fn open_or_closed(tracker: IssueTracker) -> bool {
    matches!(tracker, IssueTracker::Github | IssueTracker::Gitlab)
}

/// The plugin a stored identifier names, by its shape alone: one since removed
/// still has to read as its own tracker's.
pub fn address_tracker(identifier: &str) -> Option<&str> {
    let (id, key) = identifier.split_once(':')?;
    let id_ok = (2..=32).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let key_ok = key.starts_with(|c: char| c.is_ascii_alphanumeric()) && key.chars().all(in_key);
    (id_ok && key_ok).then_some(id)
}

/// `[\w.-]`.
pub(crate) fn in_key(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_.-".contains(c)
}

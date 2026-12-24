//! What a parsed prompt is made of.

/// What a run of a prompt is. Only the ones the editor paints are told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Prose, and every mark the editor leaves as typed: bold, code, a link, a URL.
    Text,
    Command,
    Mention,
    Issue,
    Session,
    Bot,
}

/// One run of a prompt. Runs in order are the prompt back exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub kind: Kind,
    pub text: String,
    /// The sigil-and-name half of a tag that carries more: `&Title` of
    /// `&Title (uuid)`, `#DRA-53` of `#DRA-53 Some title`.
    pub inner: Option<String>,
}

impl Run {
    pub fn new(kind: Kind, text: impl Into<String>) -> Run {
        Run {
            kind,
            text: text.into(),
            inner: None,
        }
    }

    pub fn inner(mut self, inner: impl Into<String>) -> Run {
        self.inner = Some(inner.into());
        self
    }
}

/// The path a mention names, its `@` and quotes off.
pub fn mention_path(mention: &str) -> String {
    let bare = mention.strip_prefix('@').unwrap_or(mention);
    match bare.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        Some(quoted) if !quoted.is_empty() => quoted.replace("\\\"", "\""),
        _ => bare.to_string(),
    }
}

/// The part of a mention worth reading: its file's name.
pub fn mention_name(mention: &str) -> String {
    let path = mention_path(mention);
    path.rsplit('/').next().unwrap_or_default().to_string()
}

/// What an issue's chip shows: the `#`, then the title where one was joined on.
pub fn issue_face(run: &Run) -> String {
    match &run.inner {
        Some(inner) => format!("#{}", run.text.get(inner.len() + 1..).unwrap_or_default()),
        None => run.text.clone(),
    }
}

use crate::{ExternalApp, Kind};

/// Which app the reader last opened a working directory with, by path. One for
/// the whole app: an editor is a fact about the reader, not about a session.
pub const OPEN_DIR_KEY: &str = "ade.openWith";
/// Which app a filename opens in. Apart from [`OPEN_DIR_KEY`], which holds
/// terminals too, and a terminal is no answer to "show me this file".
pub const OPEN_FILE_KEY: &str = "ade.openFileWith";
/// Which terminal the reader last had opened for them.
pub const RUN_IN_KEY: &str = "ade.runInTerminal";

/// What one button offers and remembers. A directory, a file and a terminal
/// each have their own list, their own default and their own pick.
pub struct Opener {
    /// Where the reader's pick is kept.
    pub key: &'static str,
    /// Which apps it lists.
    pub choices: fn(&[ExternalApp]) -> Vec<&ExternalApp>,
    /// Which one it opens with, given the stored path.
    pub pick: for<'a> fn(&'a [ExternalApp], Option<&str>) -> Option<&'a ExternalApp>,
    /// A file manager selects the path rather than opening it, and an editor is asked for the line.
    pub(crate) file: bool,
    /// The button's face. `None` says "Open", and leaves the app's name to the tooltip.
    pub label: Option<fn(&ExternalApp) -> String>,
    /// The tooltip, given the path. `None` says "Open in <app>".
    pub hint: Option<fn(&ExternalApp, &str) -> String>,
}

/// A session's working directory.
pub static DIR_OPENER: Opener = Opener {
    key: OPEN_DIR_KEY,
    choices: dir_choices,
    pick: |apps, stored| stored_or_first(dir_choices(apps), stored),
    file: false,
    label: None,
    hint: None,
};

/// One file.
pub static FILE_OPENER: Opener = Opener {
    key: OPEN_FILE_KEY,
    choices: file_opener_choices,
    pick: pick_file_opener,
    file: true,
    label: None,
    hint: None,
};

/// A terminal at a directory. Nothing is typed in it and nothing is run.
pub static TERMINAL_OPENER: Opener = Opener {
    key: RUN_IN_KEY,
    choices: terminal_choices,
    pick: |apps, stored| stored_or_first(terminal_choices(apps), stored),
    file: false,
    label: Some(|app| format!("Open in {}", app.name)),
    hint: Some(|app, path| format!("Opens {path} in {}", app.name)),
};

fn dir_choices(apps: &[ExternalApp]) -> Vec<&ExternalApp> {
    apps.iter().filter(|app| app.folders).collect()
}

fn terminal_choices(apps: &[ExternalApp]) -> Vec<&ExternalApp> {
    apps.iter().filter(|app| app.kind == Kind::Terminal).collect()
}

/// These buttons have to open something, so any app beats none.
fn stored_or_first<'a>(choices: Vec<&'a ExternalApp>, stored: Option<&str>) -> Option<&'a ExternalApp> {
    let kept = choices.iter().copied().find(|app| Some(app.path.as_str()) == stored);
    kept.or_else(|| choices.first().copied())
}

/// The apps worth offering for a single file: editors, and the file manager.
pub fn file_opener_choices(apps: &[ExternalApp]) -> Vec<&ExternalApp> {
    apps.iter()
        .filter(|app| matches!(app.kind, Kind::Editor | Kind::Files))
        .collect()
}

/// Which of those a filename opens in. Falls back to the file manager, never to
/// the first editor: a pick since uninstalled must not quietly become another app.
pub fn pick_file_opener<'a>(apps: &'a [ExternalApp], stored: Option<&str>) -> Option<&'a ExternalApp> {
    let choices = file_opener_choices(apps);
    let kept = choices.iter().copied().find(|app| Some(app.path.as_str()) == stored);
    kept.or_else(|| choices.into_iter().find(|app| app.kind == Kind::Files))
}

/// The URL that opens `path` at `line` in `app`. `None` where there is no line,
/// or no documented way to ask this app for one.
pub fn line_url(app: &ExternalApp, path: &str, line: Option<u32>) -> Option<String> {
    let line = line.filter(|line| *line != 0)?;
    let scheme = match app.path.rsplit('/').next()? {
        "Visual Studio Code.app" => "vscode",
        "Visual Studio Code - Insiders.app" => "vscode-insiders",
        "Cursor.app" => "cursor",
        "Windsurf.app" => "windsurf",
        "Zed.app" => "zed",
        "Zed Preview.app" => "zed-preview",
        "MacVim.app" => return Some(format!("mvim://open?url=file://{}&line={line}", encode(path))),
        "BBEdit.app" => return Some(format!("x-bbedit://open?url=file://{}&line={line}", encode(path))),
        _ => return None,
    };
    Some(format!("{scheme}://file{}:{line}", encode(path)))
}

/// `encodeURIComponent` on each segment, the slashes left as they are.
fn encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'/' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(byte as char),
            _ if byte.is_ascii_alphanumeric() => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

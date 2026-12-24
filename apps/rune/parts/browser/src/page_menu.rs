//! A page's right-click menu, which Chromium draws itself in the React app and
//! leaves to us here. Its rows and their words are Chromium's, but for Reload and
//! what a link and an image have of their own.

use rune::Tx;
use ui_base::App;
use ui_base::kit::{At, Entry, Item, Menu};
use ui_pages::browser_pane::{BrowserHost, ContextMenuCommand as Command, PageContextMenu};

use crate::calls::web;
use crate::engine;
use crate::web::Web;

const KEY: &str = "browser/page-menu";

/// The group our engine adds for what the client has no command for: `menu` in
/// `crates/pages/engine/src/dray.rs`.
const DRAY: &str = "dray-menu";

/// One a page asked for, which its engine holds open until it is answered.
pub struct Asked {
    pub tab: i64,
    pub session: String,
    pub back: bool,
    pub forward: bool,
    /// Whether the app keeps the clipboard, which Chromium then can't see into.
    pub ours: bool,
    pub of: PageContextMenu,
}

/// Puts a page's menu up at a point in the window.
pub fn open(app: &mut App, asked: Asked, (x, y): (f32, f32)) {
    dismiss(app);
    web(app).page_menu = Some(asked);
    app.open_menu(KEY, At::Point(x, y));
}

/// Lets go of a menu that was closed with nothing picked, or the page would
/// wait on it.
pub fn tidy(app: &mut App) {
    if app.menu(KEY).is_none() && app.part::<Web>().is_some_and(|w| w.page_menu.is_some()) {
        dismiss(app);
    }
}

fn dismiss(app: &mut App) {
    if let Some(asked) = web(app).page_menu.take() {
        run(app, &asked, None);
    }
}

fn run(app: &mut App, asked: &Asked, command: Option<Command>) {
    let id = asked.of.id;
    let say = move |host: &mut BrowserHost, page| {
        host.run_context_menu_action(page, id, command);
        true
    };
    engine::reply(app, asked.tab, say, None);
}

/// The commands a page's menu offers, in the groups Chromium parts them by.
fn rows(asked: &Asked) -> Vec<Vec<(String, bool, Pick)>> {
    let row = |label: &str, on, pick| (label.to_string(), on, pick);
    let of = &asked.of;
    let paste = of.can_paste || asked.ours;
    let of_dray = |ids: &[(&str, &str)]| -> Vec<_> {
        let ours = of.extensions.iter().filter(|g| g.ext_id == DRAY).flat_map(|g| &g.items);
        let named = |(id, label): &(&str, &str)| {
            let item = ours.clone().find(|i| i.id == *id)?;
            let to = Command::ExtensionItem {
                ext_id: DRAY.into(),
                item_id: item.id.clone(),
            };
            Some(row(label, item.enabled, Pick::Do(to)))
        };
        ids.iter().filter_map(named).collect()
    };
    let selected = !of.selection_text.is_empty();
    let mut groups = Vec::new();
    if of.link_url.is_some() {
        groups.push(vec![
            row("Open link in new tab", true, Pick::OpenLink),
            row("Copy link address", true, Pick::CopyLink),
        ]);
    }
    if of.is_image && of.has_image_contents {
        groups.push(vec![row("Copy image", true, Pick::Do(Command::CopyImage))]);
    }
    if of.is_editable {
        groups.push(of_dray(&[("undo", "Undo"), ("redo", "Redo")]));
        groups.push(vec![
            row("Cut", of.can_cut, Pick::Cut),
            row("Copy", of.can_copy, Pick::Copy),
            row("Paste", paste, Pick::Paste(Command::Paste)),
            row("Paste as plain text", paste, Pick::Paste(Command::PastePlain)),
        ]);
        groups.push(vec![row("Select all", of.can_select_all, Pick::Do(Command::SelectAll))]);
        if let Some(word) = of.misspelled_word.clone().filter(|w| !w.is_empty()) {
            let replaces = |word: &String| {
                let to = Command::ReplaceMisspelling { word: word.clone() };
                row(word, true, Pick::Do(to))
            };
            let learn = Command::AddToDictionary { word };
            let mut last = vec![row("Add to dictionary", true, Pick::Do(learn))];
            if of.suggestions.is_empty() {
                last.insert(0, row("No spelling suggestions", false, Pick::Do(Command::Reload)));
            } else {
                groups.push(of.suggestions.iter().map(replaces).collect());
            }
            groups.push(last);
        }
    } else if selected {
        groups.push(vec![row("Copy", true, Pick::Copy)]);
    } else {
        groups.push(vec![
            row("Back", asked.back, Pick::Do(Command::Back)),
            row("Forward", asked.forward, Pick::Do(Command::Forward)),
            row("Reload", true, Pick::Do(Command::Reload)),
        ]);
        groups.push(of_dray(&[("print", "Print…"), ("source", "View page source")]));
    }
    groups.retain(|group| !group.is_empty());
    groups
}

#[derive(Clone, Debug, PartialEq)]
enum Pick {
    OpenLink,
    CopyLink,
    Cut,
    Copy,
    Paste(Command),
    Do(Command),
}

fn pick(app: &mut App, pick: &Pick, tx: &mut Tx) {
    app.menu = None;
    let Some(asked) = web(app).page_menu.take() else { return };
    // Where Chromium's own clipboard is not the window's, the text goes by ours.
    let ours = asked.ours;
    let command = match pick {
        Pick::OpenLink => {
            let link = asked.of.link_url.as_deref().unwrap_or_default();
            engine::open_beside(app, &asked.session, asked.tab, link);
            None
        }
        Pick::CopyLink => {
            tx.copy(asked.of.link_url.clone().unwrap_or_default());
            None
        }
        Pick::Cut => Some(if ours { Command::CutToHost } else { Command::Cut }),
        Pick::Copy => Some(if ours { Command::CopyToHost } else { Command::Copy }),
        Pick::Paste(_) if ours => {
            let tab = asked.tab;
            tx.read_clipboard(move |app: &mut App, held, _| {
                let text = held.text().to_string();
                let say = move |host: &mut BrowserHost, page| {
                    host.paste_host_clipboard(page, &text);
                    true
                };
                engine::reply(app, tab, say, None);
            });
            None
        }
        Pick::Paste(command) | Pick::Do(command) => Some(command.clone()),
    };
    run(app, &asked, command);
}

/// Floats the menu while it is open.
pub fn float(app: &App) {
    let asked = app.part::<Web>().and_then(|w| w.page_menu.as_ref());
    let Some((open, asked)) = app.menu(KEY).zip(asked) else {
        return;
    };
    let mut entries: Vec<Entry<App>> = Vec::new();
    for group in rows(asked) {
        if !entries.is_empty() {
            entries.push(Entry::Separator);
        }
        entries.extend(group.into_iter().map(|(label, on, to)| {
            let item = Item::new(label).disabled(!on);
            item.on_select(move |app: &mut App, tx: &mut Tx| pick(app, &to, tx))
                .into()
        }));
    }
    let menu = Menu::new(KEY, open.at.clone(), entries).ui_text();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn said(change: impl FnOnce(&mut PageContextMenu)) -> Vec<String> {
        let mut of = serde_json::from_value(json!({ "id": 1, "x": 0, "y": 0 })).unwrap();
        change(&mut of);
        let asked = Asked {
            tab: 1,
            session: "s".into(),
            back: true,
            forward: false,
            ours: false,
            of,
        };
        let on = rows(&asked).into_iter().flatten();
        on.filter(|(_, on, _)| *on).map(|(label, ..)| label).collect()
    }

    #[test]
    fn offers_what_is_under_the_pointer() {
        assert_eq!(said(|_| ()), ["Back", "Reload"]);
        assert_eq!(said(|m| m.selection_text = "words".into()), ["Copy"]);
        let link = said(|m| {
            m.link_url = Some("https://acme.dev/".into());
            m.selection_text = "words".into();
        });
        assert_eq!(link, ["Open link in new tab", "Copy link address", "Copy"]);
        let image = said(|m| (m.is_image, m.has_image_contents) = (true, true));
        assert_eq!(image, ["Copy image", "Back", "Reload"]);
        let field = said(|m| {
            m.is_editable = true;
            m.can_paste = true;
            m.can_select_all = true;
        });
        assert_eq!(field, ["Paste", "Paste as plain text", "Select all"]);
        let misspelled = said(|m| {
            m.is_editable = true;
            m.misspelled_word = Some("mispeling".into());
            m.suggestions = vec!["misspelling".into(), "dispelling".into()];
        });
        assert_eq!(misspelled, ["misspelling", "dispelling", "Add to dictionary"]);
    }

    #[test]
    fn offers_what_only_our_engine_does() {
        let ours = |m: &mut PageContextMenu| {
            let item = |id: &str, on| json!({ "id": id, "title": "", "enabled": on });
            let items = [
                item("undo", true),
                item("redo", false),
                item("print", true),
                item("source", true),
            ];
            let groups = json!([
                { "ext_id": "another", "title": "Another", "items": [item("undo", true)] },
                { "ext_id": DRAY, "title": "", "items": items },
            ]);
            m.extensions = serde_json::from_value(groups).unwrap();
        };
        assert_eq!(said(ours), ["Back", "Reload", "Print…", "View page source"]);
        let field = said(|m| {
            ours(m);
            m.is_editable = true;
        });
        assert_eq!(field, ["Undo"]);
        let words = said(|m| {
            ours(m);
            m.selection_text = "words".into();
        });
        assert_eq!(words, ["Copy"]);
    }
}

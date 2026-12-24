use std::time::Duration;

use dray_core::byo_boat::market::PluginListing;
use rune::Tx;
use serde_json::{Value, json};
use ui_base::{App, Reply, error_text};

use crate::pictures::Pictures;
use crate::{Installed, LOCAL, after, refresh};

const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// What the app knows of the marketplace. Every server reads the same index, so
/// whichever one was asked last is the answer.
#[derive(Default)]
pub struct Market {
    /// `None` until a read has landed.
    pub listings: Option<Vec<PluginListing>>,
    /// Why the last read failed. What was read before stays.
    pub error: Option<String>,
    pub installed: Installed,
    pub pictures: Pictures,
    /// Which read is out, so an answer to one given up on is dropped.
    reading: Option<u64>,
    reads: u64,
    /// Whether the marketplace is on screen, the one place that draws faces.
    pub(crate) faces: bool,
    asked: bool,
}

impl Market {
    pub fn loading(&self) -> bool {
        self.reading.is_some()
    }

    pub fn listing(&self, name: &str) -> Option<&PluginListing> {
        self.listings.as_ref()?.iter().find(|l| l.name == name)
    }

    /// A plugin's own mark, once the marketplace has been read and has one.
    pub fn icon(&self, id: &str) -> Option<&rune::Pixels> {
        self.pictures.icon(self.listing(id)?.icon.as_deref()?)
    }

    fn land(&mut self, read: u64, reply: Result<Vec<PluginListing>, String>) -> bool {
        if self.reading != Some(read) {
            return false;
        }
        self.reading = None;
        match reply {
            Ok(listings) => {
                self.listings = Some(listings);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        true
    }
}

/// Reads the marketplace through `server`, unless a read is already out. A
/// failure keeps what was shown.
pub fn load(app: &mut App, server: &str, fresh: bool) {
    let market = app.part_mut::<Market>();
    if market.loading() {
        return;
    }
    market.reads += 1;
    let read = market.reads;
    market.reading = Some(read);
    // A call lost to a reconnect would hold every later read, so it is given up on.
    after(app, READ_TIMEOUT, move |app| {
        // `String(new Error(…))`, which is how React shows it.
        let late = Err("Error: the server took too long".into());
        app.part_mut::<Market>().land(read, late);
    });
    call(
        app,
        server,
        "plugin_listings",
        json!({ "fresh": fresh }),
        move |app, reply, _| {
            let reply = match reply {
                // One this build can't read is left out rather than costing the rest.
                Ok(Value::Array(all)) => Ok(all.into_iter().filter_map(listing).collect()),
                Ok(_) => Ok(Vec::new()),
                Err(e) => Err(error_text(&e)),
            };
            if app.part_mut::<Market>().land(read, reply) {
                Pictures::load(app);
            }
        },
    );
}

fn listing(value: Value) -> Option<PluginListing> {
    serde_json::from_value(value)
        .inspect_err(|e| log::warn!("unreadable listing: {e}"))
        .ok()
}

/// Fetches authors' faces from GitHub while the marketplace is on screen, and
/// never for a read made for a mark alone.
pub fn show_faces(app: &mut App, on: bool) {
    app.part_mut::<Market>().faces = on;
    if on {
        Pictures::load(app);
    }
}

/// Reads the marketplace once for a plugin's mark, where nothing has yet.
pub fn ensure(app: &mut App) {
    let market = app.part_mut::<Market>();
    if market.asked || market.listings.is_some() {
        return;
    }
    market.asked = true;
    load(app, LOCAL, false);
}

/// Installs `listing` on `server` at the commit the reader was shown: the
/// server refuses if it moved since. `done` runs once what is installed is read again.
pub fn install(
    app: &mut App,
    listing: &PluginListing,
    server: &str,
    done: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    let source = format!("{}@{}", listing.name, listing.commit);
    write(app, server, "plugin_add", json!({ "source": source }), done);
}

/// Takes plugin `id` off `server`, which refuses while an account on it is connected.
pub fn remove(
    app: &mut App,
    id: &str,
    server: &str,
    done: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    write(app, server, "plugin_remove", json!({ "id": id }), done);
}

fn write(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    done: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    call(app, server, cmd, args, move |app, reply, tx| match reply {
        Ok(_) => refresh(app, move |app, tx| done(app, Ok(()), tx)),
        Err(e) => done(app, Err(error_text(&e)), tx),
    });
}

/// Where a listing's code is, at the commit Dray installs.
pub fn source(l: &PluginListing) -> String {
    let at = format!("https://github.com/{}/tree/{}", l.repo, l.commit);
    match l.path.as_deref() {
        Some(path) if !path.is_empty() => format!("{at}/{path}"),
        _ => at,
    }
}

/// `invoke(cmd, args, server)`. The wire holds This Mac's connection alone until
/// `machines` is done, so another server's call fails rather than landing here.
pub(crate) fn call(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    if server != LOCAL {
        let why = Value::from(format!("{server} isn't connected"));
        return land(app, Err(why), &mut Tx::default());
    }
    app.call(cmd, args, land);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(name: &str) -> Value {
        json!({ "name": name, "kind": "sandbox", "title": name, "description": "", "author": "ada", "repo": "ada/plugins", "commit": "abc1234def" })
    }

    fn loaded(app: &mut App, listings: Value) {
        app.answers(&[("plugin_listings", listings)]);
        load(app, LOCAL, false);
    }

    #[test]
    fn a_failed_read_keeps_what_was_shown() {
        let mut app = App::bare();
        loaded(&mut app, json!([plugin("nimbus")]));
        app.answers(&[]);
        load(&mut app, LOCAL, true);
        let market = market(&app);
        assert_eq!(market.listings.as_ref().map(Vec::len), Some(1));
        assert_eq!(market.error.as_deref(), Some("no fixture for `plugin_listings`"));
        loaded(&mut app, json!([]));
        assert_eq!(super::super::market(&app).unwrap().error, None);
    }

    fn market(app: &App) -> &Market {
        crate::market(app).expect("read")
    }

    #[test]
    fn an_answer_to_a_read_given_up_on_is_dropped() {
        let mut market = Market {
            reading: Some(2),
            reads: 2,
            ..Market::default()
        };
        assert!(!market.land(1, Ok(Vec::new())));
        assert!(market.loading() && market.listings.is_none());
        assert!(market.land(2, Err("late".into())));
        assert!(!market.loading());
    }

    #[test]
    fn a_listing_this_build_cannot_read_costs_itself_alone() {
        let mut app = App::bare();
        loaded(&mut app, json!([{ "name": "odd" }, plugin("nimbus")]));
        let market = market(&app);
        assert!(market.listing("nimbus").is_some() && market.listing("odd").is_none());
    }

    #[test]
    fn a_mark_asks_for_the_marketplace_once() {
        let mut app = App::bare();
        ensure(&mut app);
        assert!(market(&app).error.is_some());
        app.answers(&[("plugin_listings", json!([plugin("nimbus")]))]);
        ensure(&mut app);
        assert!(market(&app).listings.is_none());
    }

    #[test]
    fn the_source_is_the_commit_installed_and_its_folder() {
        let mut l = listing(plugin("nimbus")).unwrap();
        assert_eq!(source(&l), "https://github.com/ada/plugins/tree/abc1234def");
        l.path = Some("nimbus".into());
        assert_eq!(source(&l), "https://github.com/ada/plugins/tree/abc1234def/nimbus");
        l.path = Some(String::new());
        assert_eq!(source(&l), "https://github.com/ada/plugins/tree/abc1234def");
    }
}

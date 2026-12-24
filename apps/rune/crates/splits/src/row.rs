//! What a row of tabs makes of its groups: which tabs it draws, what a tab
//! dragged off it would do, and what the cards are told of it (`ViewTabs.tsx`).

use std::collections::HashMap;

use rune::El;
use ui_base::App;
use ui_base::kit::frame::split_host;

use crate::Splits;
use crate::panes::{Head, Hint, Key, Side, room_for, target};

/// Off a Mac and Windows a page is the one window the engine draws, so it
/// cannot be split out.
const PAGES: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// One tab of a row, as the row knows it.
#[derive(Clone)]
pub struct Tab {
    pub key: Key,
    pub icon: El,
    pub label: String,
    pub active: bool,
    /// Whether its cross takes it away: not while a recording films it.
    pub closes: bool,
    /// The task a resting pointer reads ahead of the click.
    pub prefetch: Option<String>,
}

/// The tabs a row draws of all it holds: a group is one tab in its lead's slot,
/// handed its members, left to right, by `group`. `picks` are the stand-ins of a
/// bot's picks, which name one split out even while its files hold its place.
pub fn fold<T>(
    app: &App,
    row: &str,
    mut tabs: Vec<T>,
    picks: &[Tab],
    tab: impl Fn(&T) -> Tab,
    group: impl Fn(&mut T, Vec<Tab>),
) -> Vec<T> {
    let Some(panes) = crate::of(app).map(|s| &s.panes).filter(|p| !p.groups(row).is_empty()) else {
        return tabs;
    };
    let known: HashMap<Key, Tab> = tabs.iter().map(&tab).map(|t| (t.key.clone(), t)).collect();
    let named = |key: &Key| known.get(key).or_else(|| picks.iter().find(|p| p.key == *key)).cloned();
    tabs.retain(|t| !panes.is_split(row, &tab(t).key));
    for each in &mut tabs {
        let key = tab(each).key;
        if let Some(held) = panes.groups(row).iter().find(|g| g.lead == key) {
            group(each, held.keys.iter().filter_map(named).collect());
        }
    }
    tabs
}

/// Tells the cards what the row holds now, before the frame that draws them:
/// what each is called, which group is lit, and which members have gone.
/// `loaded` is whether the browser has said what its pages are. Answers whether
/// anything moved.
pub fn sync(app: &mut App, row: &str, tabs: &[Tab], picks: &[Tab], loaded: bool) -> bool {
    if crate::of(app).is_none_or(|s| s.panes.groups(row).is_empty()) {
        return false;
    }
    let panes = &mut app.part_mut::<Splits>().panes;
    let find = |key: &str| tabs.iter().chain(picks).find(|t| t.key == key);
    // Not while the pages are still loading.
    let loading = |k: &str| !loaded && k.starts_with("page:");
    let mut moved = panes.prune(row, |k| k == "changes" || find(k).is_some() || loading(k));
    // A lead needs a tab of its own to draw the group on: a pick whose files
    // took its place hands the group to the next member.
    let own = |k: &str| tabs.iter().any(|t| t.key == k) || loading(k);
    let leads = panes.groups(row).iter().map(|g| &g.lead);
    let dead: Vec<Key> = leads.filter(|k| !own(k)).cloned().collect();
    moved |= panes.prune(row, |k| !dead.iter().any(|d| d == k));

    // A member is lit through its group, never alone: one reached some other
    // way, by a file link in the chat or a page the agent brought forward,
    // leaves its group for the main view. Only on the change.
    let members: Vec<Key> = panes.groups(row).iter().flat_map(|g| g.members()).cloned().collect();
    // The stand-in speaks for a pick whose files hold its place.
    let active = |key: &str| match key.starts_with("pick:") {
        true => picks.iter().any(|p| p.key == key && p.active),
        false => tabs.iter().any(|t| t.key == key && t.active),
    };
    let lit: Vec<_> = members.into_iter().filter(|k| active(k)).collect();
    let lit: Vec<_> = lit.into_iter().map(|k| (row.to_string(), k)).collect();
    let was = std::mem::replace(&mut panes.lit, lit.clone());
    for (row, new) in lit.iter().filter(|l| !was.contains(l)) {
        moved |= panes.remove(row, new);
    }

    let heads = panes.groups(row).iter().flat_map(|g| g.members());
    let heads = heads.filter_map(|k| find(k)).map(|t| {
        let (icon, label) = (t.icon.clone(), t.label.clone());
        (t.key.clone(), Head { icon, label })
    });
    let heads = heads.collect();
    panes.set_heads(row, heads);
    let lead = panes.groups(row).iter().map(|g| &g.lead).find(|lead| active(lead));
    let lead = lead.cloned();
    moved | panes.light(row, lead)
}

/// Whether a tab can be dragged out of the row. A blank has no page to show;
/// Files with nothing open is a tree whose clicks belong to the main view; a
/// `grouped` tab stays whole.
pub fn splittable(key: &str, grouped: bool) -> bool {
    let kinds = ["page:", "file:", "task:", "pick:", "pickfile:"];
    !grouped && (key == "changes" || kinds.iter().any(|k| key.starts_with(k))) && (PAGES || !key.starts_with("page:"))
}

/// The view a tab dragged out joins: the lit tab's, or its neighbour's where
/// the lit one is the tab being dragged, which hands the view over as closing it
/// would. A blank has no page to sit beside. `tabs` is what the row draws, each
/// with whether it is lit.
pub fn lead_for<'a>(tabs: &[(&'a str, bool)], key: &str) -> Option<&'a str> {
    let lit = tabs.iter().find(|t| t.1).map(|t| t.0);
    let at = tabs.iter().position(|t| t.0 == key)?;
    let lead = match lit {
        Some(lit) if lit == key => {
            let near = [at.checked_sub(1), Some(at + 1)].into_iter().flatten();
            let near = near.filter_map(|i| tabs.get(i)).chain(tabs);
            near.map(|t| t.0).find(|t| *t != key)
        }
        lit => lit,
    };
    lead.filter(|l| !l.starts_with("blank:"))
}

/// A tab held at `at`, off its row, or back on it. Answers whether letting go
/// there would split it out, beside `lead`'s view and the cards already with it.
pub fn over(app: &mut App, row: &str, lead: Option<&str>, key: &str, at: Option<[f32; 2]>) -> bool {
    let panes = &mut app.part_mut::<Splits>().panes;
    let to = lead.zip(at).and_then(|(lead, at)| {
        let held = panes.groups(row).iter().find(|g| g.lead == lead);
        let cards = held.map_or_else(|| vec![lead], |g| g.keys.iter().map(String::as_str).collect::<Vec<_>>());
        target(at, split_host(), room_for(cards.into_iter().chain([key])))
    });
    if let Some((side, _)) = to {
        panes.side = side;
    }
    panes.hint = to.map(|(side, room)| Hint {
        row: row.into(),
        key: key.into(),
        label: room.then_some(match side {
            Side::Left => "Split left",
            Side::Right => "Split right",
        }),
        side,
    });
    to.is_some_and(|(_, room)| room)
}

/// Lets a tab go beside `lead`'s view, on the side it was last held over. One
/// of a pick's files takes the pick. The row hands its own view over first.
pub fn split_out(app: &mut App, row: &str, lead: &str, key: &str) {
    let pick = key.strip_prefix("pickfile:").and_then(|k| k.split(':').next());
    let key = pick.map_or_else(|| key.into(), |id| format!("pick:{id}"));
    let panes = &mut app.part_mut::<Splits>().panes;
    panes.add(row, lead, &key, panes.side);
}

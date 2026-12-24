//! Tabs put side by side: a session's split groups, each card's share of the
//! width, and the tab held over the main view (`splitPanes.ts`).

use std::collections::HashMap;

use rune::El;
use ui_base::CHAT_MIN;

/// A tab's name in its row: `chat`, `changes`, `page:<id>`, `file:<path>`,
/// `task:<session>`, `pick:<id>`…
pub type Key = String;

/// The narrowest a pane gets, the main view included. A drop that would leave
/// any narrower is refused, which is the only cap on how many there are.
pub const PANE_MIN: f32 = 320.0;
/// The gap between two cards.
pub const GAP: f32 = 6.0;
/// The narrowest a drag between two cards leaves either.
pub const CARD_MIN: f32 = 200.0;

/// One group of cards. The row draws it as one tab in the lead's slot; the
/// others keep their own slots in the row's order, so a pane closed puts its
/// tab back where it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The tab whose view the main column draws.
    pub lead: Key,
    /// Every member, the lead among them, left to right as the cards sit.
    pub keys: Vec<Key>,
}

impl Group {
    /// Every tab sitting behind the lead, out of the row.
    pub fn members(&self) -> impl Iterator<Item = &Key> {
        self.keys.iter().filter(|k| **k != self.lead)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Left,
    #[default]
    Right,
}

/// What a card's header draws, published by the row that knows it.
#[derive(Clone)]
pub struct Head {
    pub icon: El,
    pub label: String,
}

/// A tab held over the main view: the drop that would split it out, and on
/// which side.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    /// The session whose row it came from.
    pub row: String,
    pub key: Key,
    /// `None` where there is no room for it.
    pub label: Option<&'static str>,
    pub side: Side,
}

/// One row's arrangement. In memory, like the row's order.
#[derive(Default)]
struct Row {
    groups: Vec<Group>,
    /// The lead of the group whose tab is lit.
    lit: Option<Key>,
    heads: HashMap<Key, Head>,
    /// Each card's share of the width. One not in it has 1; a drag sets every
    /// card on screen to its width in points.
    weights: HashMap<Key, f32>,
}

/// Every row's groups, by the row's session.
#[derive(Default)]
pub struct Panes {
    rows: HashMap<String, Row>,
    pub hint: Option<Hint>,
    /// The side the last hover over the main view picked, read on release.
    pub(crate) side: Side,
    /// The members lit on their own when the row was last read.
    pub(crate) lit: Vec<(String, Key)>,
}

/// A pick's own files go with the pick.
fn covers(member: &str, key: &str) -> bool {
    let of = |id: &str| key.strip_prefix("pickfile:").and_then(|k| k.strip_prefix(id));
    member == key
        || member
            .strip_prefix("pick:")
            .and_then(of)
            .is_some_and(|k| k.starts_with(':'))
}

/// A chat's or a task's card keeps the chat's floor; any other has none of its own.
pub fn own_min(key: &str) -> f32 {
    if key == "chat" || key.starts_with("task:") {
        CHAT_MIN
    } else {
        0.0
    }
}

/// The narrowest a row of cards may be drawn at to take one more.
pub fn room_for<'a>(cards: impl IntoIterator<Item = &'a str>) -> f32 {
    let widths = cards.into_iter().map(|key| own_min(key).max(PANE_MIN) + GAP);
    (widths.sum::<f32>() - GAP).max(0.0)
}

/// Whether a point over the main view and its cards would split a tab out: on
/// which side, the half it is over, and whether they are at least `need` wide.
pub fn target([x, y]: [f32; 2], [left, top, w, h]: [f32; 4], need: f32) -> Option<(Side, bool)> {
    if w <= 0.0 || x < left || x > left + w || y < top || y > top + h {
        return None;
    }
    let side = if x < left + w / 2.0 { Side::Left } else { Side::Right };
    Some((side, w >= need))
}

impl Panes {
    pub fn groups(&self, row: &str) -> &[Group] {
        self.rows.get(row).map_or(&[], |r| &r.groups)
    }

    /// The group whose tab is lit, whose cards are up.
    pub fn lit_group(&self, row: &str) -> Option<&Group> {
        let held = self.rows.get(row)?;
        held.groups.iter().find(|g| Some(&g.lead) == held.lit.as_ref())
    }

    /// The lit group's cards, the lead left out: what is drawn beside the main view.
    pub fn split_panes(&self, row: &str) -> Vec<Key> {
        let lit = self.lit_group(row);
        lit.map(|g| g.members().cloned().collect()).unwrap_or_default()
    }

    /// Said by the row, which alone knows which tab is lit.
    pub fn light(&mut self, row: &str, lead: Option<Key>) -> bool {
        if self.rows.get(row).and_then(|r| r.lit.as_ref()) == lead.as_ref() {
            return false;
        }
        self.rows.entry(row.into()).or_default().lit = lead;
        true
    }

    /// Whether `key` sits in a group behind its lead, so out of the row.
    pub fn is_split(&self, row: &str, key: &str) -> bool {
        self.groups(row).iter().any(|g| g.members().any(|m| covers(m, key)))
    }

    /// Whether `key` is a card whose group's tab is not lit: mounted, and hidden.
    pub fn rests(&self, row: &str, key: &str) -> bool {
        let lit = self.lit_group(row).map(|g| &g.lead);
        let resting = self.groups(row).iter().filter(|g| Some(&g.lead) != lit);
        resting.flat_map(Group::members).any(|k| k == key)
    }

    /// Keeps `next`, each group's lead among its keys: one gone hands the group
    /// to its leftmost card. A group of one is just its tab again.
    fn save(&mut self, row: &str, mut next: Vec<Group>) {
        next.retain(|g| g.keys.len() > 1);
        for group in &mut next {
            if !group.keys.contains(&group.lead) {
                group.lead = group.keys[0].clone();
            }
        }
        self.rows.entry(row.into()).or_default().groups = next;
    }

    /// Puts `key` at `side`'s end of `lead`'s group, or makes one of the two.
    /// Out of any group it was in first.
    pub fn add(&mut self, row: &str, lead: &str, key: &str, side: Side) {
        if lead == key {
            return;
        }
        let mut next = self.groups(row).to_vec();
        next.iter_mut().for_each(|g| g.keys.retain(|k| k != key));
        let at = next.iter().position(|g| g.lead == lead).unwrap_or_else(|| {
            next.push(Group {
                lead: lead.into(),
                keys: vec![lead.into()],
            });
            next.len() - 1
        });
        let keys = &mut next[at].keys;
        keys.insert(if side == Side::Left { 0 } else { keys.len() }, key.into());
        // Equal again: a card dropped in beside dragged ones would get a share
        // measured in different units.
        let weights = &mut self.rows.entry(row.into()).or_default().weights;
        for k in keys.iter() {
            weights.remove(k);
        }
        self.save(row, next);
    }

    /// ⌥-drag inside a group's tab: `key` to place `to` among the cards.
    pub fn move_in(&mut self, row: &str, lead: &str, key: &str, to: usize) {
        let mut next = self.groups(row).to_vec();
        for group in next.iter_mut().filter(|g| g.lead == lead) {
            group.keys.retain(|k| k != key);
            group.keys.insert(to.min(group.keys.len()), key.into());
        }
        self.save(row, next);
    }

    /// `key`'s share of the split's width.
    pub fn weight(&self, row: &str, key: &str) -> f32 {
        let held = self.rows.get(row).and_then(|r| r.weights.get(key));
        held.copied().unwrap_or(1.0)
    }

    pub fn set_weights(&mut self, row: &str, next: impl IntoIterator<Item = (Key, f32)>) {
        self.rows.entry(row.into()).or_default().weights.extend(next);
    }

    /// Takes `key` out of its group, back to its own tab.
    pub fn remove(&mut self, row: &str, key: &str) -> bool {
        self.prune(row, |k| k != key)
    }

    /// Drops every member `keep` refuses: a page closed, a task gone. Answers
    /// whether one went.
    pub fn prune(&mut self, row: &str, keep: impl Fn(&str) -> bool) -> bool {
        let mut next = self.groups(row).to_vec();
        if next.iter().flat_map(|g| &g.keys).all(|k| keep(k)) {
            return false;
        }
        next.iter_mut().for_each(|g| g.keys.retain(|k| keep(k)));
        self.save(row, next);
        true
    }

    /// Said by the row, which knows what its tabs are called and look like.
    pub fn set_heads(&mut self, row: &str, next: HashMap<Key, Head>) {
        self.rows.entry(row.into()).or_default().heads = next;
    }

    pub fn head(&self, row: &str, key: &str) -> Option<&Head> {
        self.rows.get(row)?.heads.get(key)
    }

    /// Lets a deleted session's arrangement go.
    pub fn forget(&mut self, row: &str) {
        self.rows.remove(row);
    }
}

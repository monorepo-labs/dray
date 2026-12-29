//! Split groups: sessions put side by side in one grid (`groups.ts`), and what
//! a full-width view does to the right pane (`sidebarAuto.ts`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Where groups are kept. A group is a way of looking at sessions, so losing
/// one costs the view and never the work.
pub const GROUPS_KEY: &str = "ade.splitGroups";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Split {
    /// Names the group, and survives others dissolving.
    pub id: u64,
    /// Left to right, each top to bottom. Every column holds at least one pane.
    pub columns: Vec<Vec<String>>,
    /// The space it was made in. One made with every project up is drawn
    /// inside no space.
    #[serde(default)]
    pub space: Option<String>,
}

/// Where on a pane a row is let go. The centre replaces it; the edges open beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Center,
    Top,
    Bottom,
    Left,
    Right,
}

/// The drop anchor of the empty main column, where a drop opens the session whole.
pub const EMPTY_VIEW: &str = "";

type Columns = Vec<Vec<String>>;

impl Split {
    pub fn name(&self) -> String {
        format!("Group {}", self.id)
    }

    /// Left to right, each top to bottom, as the sidebar's run reads.
    pub fn members(&self) -> impl Iterator<Item = &str> {
        self.columns.iter().flatten().map(String::as_str)
    }

    pub fn holds(&self, session: &str) -> bool {
        self.members().any(|id| id == session)
    }

    /// Row by row, each left to right: what the pane chords walk and the
    /// headers number, as the eye reads a grid.
    pub fn pane_order(&self) -> Vec<&str> {
        let rows = self.columns.iter().map(Vec::len).max().unwrap_or(0);
        (0..rows)
            .flat_map(|r| self.columns.iter().filter_map(move |c| c.get(r)))
            .map(String::as_str)
            .collect()
    }

    fn stands(&self) -> bool {
        self.members().nth(1).is_some()
    }
}

pub fn group_of<'a>(groups: &'a [Split], session: &str) -> Option<&'a Split> {
    groups.iter().find(|g| g.holds(session))
}

fn without(columns: &[Vec<String>], session: &str) -> Columns {
    let kept = columns
        .iter()
        .map(|c| c.iter().filter(|id| *id != session).cloned().collect::<Vec<_>>());
    kept.filter(|c| !c.is_empty()).collect()
}

/// The columns with `dropped` landed on `anchor`'s pane, or `None` where the
/// anchor is not in the grid. One already in it is moved, never doubled, and
/// at the centre the two trade places.
pub fn place(columns: &[Vec<String>], anchor: &str, dropped: &str, region: Region) -> Option<Columns> {
    if anchor == dropped {
        return None;
    }
    let mut cols = without(columns, dropped);
    let (ci, ri) = cols
        .iter()
        .enumerate()
        .find_map(|(ci, c)| Some((ci, c.iter().position(|id| id == anchor)?)))?;
    match region {
        Region::Center if columns.iter().flatten().any(|id| id == dropped) => {
            cols = columns.to_vec();
            for id in cols.iter_mut().flatten() {
                if id == anchor {
                    *id = dropped.into();
                } else if id == dropped {
                    *id = anchor.into();
                }
            }
        }
        Region::Center => cols[ci][ri] = dropped.into(),
        Region::Top => cols[ci].insert(ri, dropped.into()),
        Region::Bottom => cols[ci].insert(ri + 1, dropped.into()),
        Region::Left => cols.insert(ci, vec![dropped.into()]),
        Region::Right => cols.insert(ci + 1, vec![dropped.into()]),
    }
    Some(cols)
}

/// What a drop would do, as the drop zone says it, or `None` where nothing
/// would happen. `groups` is the active space's own: one elsewhere is not on
/// screen to drop into.
pub fn drop_label(groups: &[Split], anchor: &str, dropped: &str, region: Region) -> Option<&'static str> {
    if anchor == EMPTY_VIEW {
        return Some("Open");
    }
    let target = group_of(groups, anchor);
    // Replacing a single view is opening the session, which a click does.
    if target.is_none() && region == Region::Center {
        return None;
    }
    let before = target.map_or_else(|| vec![vec![anchor.to_string()]], |g| g.columns.clone());
    let after = place(&before, anchor, dropped, region)?;
    if after == before {
        return None;
    }
    let inside = before.iter().flatten().any(|id| id == dropped);
    let moving = inside || (region != Region::Center && group_of(groups, dropped).is_some());
    Some(match (region, moving) {
        (Region::Center, false) => "Replace",
        (Region::Top, false) => "Open above",
        (Region::Bottom, false) => "Open below",
        (Region::Left, false) => "Open on the left",
        (Region::Right, false) => "Open on the right",
        (Region::Center, true) => "Swap",
        (Region::Top, true) => "Move above",
        (Region::Bottom, true) => "Move below",
        (Region::Left, true) => "Move to the left",
        (Region::Right, true) => "Move to the right",
    })
}

/// Puts `dropped` on `anchor`'s pane: into the anchor's group in this space,
/// or a new group of the two. Both leave any other group first, the anchor's
/// in another space included, since that one is not on screen here.
pub fn open_beside(groups: &[Split], anchor: &str, dropped: &str, region: Region, space: Option<&str>) -> Vec<Split> {
    let here: Vec<Split> = groups.iter().filter(|g| g.space.as_deref() == space).cloned().collect();
    if drop_label(&here, anchor, dropped, region).is_none() {
        return groups.to_vec();
    }
    let target = group_of(&here, anchor);
    let mut rest = groups.to_vec();
    for id in [dropped, anchor] {
        // Found by the whole group and not its number, as React finds it by identity.
        if group_of(&rest, id).is_some_and(|old| Some(old) != target) {
            rest = close_pane(&rest, id);
        }
    }
    let alone = [vec![anchor.to_string()]];
    let Some(columns) = place(target.map_or(&alone[..], |g| &g.columns), anchor, dropped, region) else {
        return groups.to_vec();
    };
    if let Some(target) = target {
        if let Some(held) = rest.iter_mut().find(|g| *g == target) {
            held.columns = columns;
        }
        rest.retain(Split::stands);
    } else {
        let id = rest.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        let space = space.map(Into::into);
        rest.push(Split { id, columns, space });
    }
    rest
}

/// Takes one session out of its group. A group left with one member is none.
pub fn close_pane(groups: &[Split], session: &str) -> Vec<Split> {
    let mut left = groups.to_vec();
    for group in left.iter_mut().filter(|g| g.holds(session)) {
        group.columns = without(&group.columns, session);
    }
    left.retain(Split::stands);
    left
}

/// Drops members the index no longer lists. `None` where nothing changed, so
/// the caller can skip the write.
pub fn prune(groups: &[Split], present: &HashSet<&str>) -> Option<Vec<Split>> {
    let mut kept = groups.to_vec();
    for group in &mut kept {
        for column in &mut group.columns {
            column.retain(|id| present.contains(id.as_str()));
        }
        group.columns.retain(|c| !c.is_empty());
    }
    kept.retain(Split::stands);
    (kept != groups).then_some(kept)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelMove {
    Hide,
    Restore,
}

/// One change of view, as the right pane's own rule reads it.
#[derive(Clone, Copy, Debug)]
pub struct ViewMove {
    pub from_chat: bool,
    pub to_chat: bool,
    /// Another session, group or crew took the pane this redraw.
    pub key_moved: bool,
    /// The reader's setting.
    pub enabled: bool,
    pub open: bool,
    /// Leaving Chat is what closed this key's pane.
    pub claimed: bool,
}

/// What arriving at or leaving a full-width view does to the right pane. Every
/// view but Chat wants the width, so a move between two of them is neither.
pub fn panel_move(m: ViewMove) -> Option<PanelMove> {
    if m.to_chat {
        return m.claimed.then_some(PanelMove::Restore);
    }
    (m.enabled && m.open && m.from_chat && !m.key_moved).then_some(PanelMove::Hide)
}

#[cfg(test)]
mod tests {
    use super::Region::*;
    use super::*;

    fn cols(columns: &[&[&str]]) -> Columns {
        columns
            .iter()
            .map(|c| c.iter().map(|id| id.to_string()).collect())
            .collect()
    }

    fn group(id: u64, columns: &[&[&str]]) -> Split {
        Split {
            id,
            columns: cols(columns),
            space: None,
        }
    }

    fn put(columns: &[&[&str]], anchor: &str, dropped: &str, region: Region) -> Option<Columns> {
        place(&cols(columns), anchor, dropped, region)
    }

    #[test]
    fn a_drop_opens_beside_above_below_and_replaces_at_the_centre() {
        assert_eq!(put(&[&["a"]], "a", "b", Right), Some(cols(&[&["a"], &["b"]])));
        assert_eq!(put(&[&["a"]], "a", "b", Left), Some(cols(&[&["b"], &["a"]])));
        assert_eq!(put(&[&["a"]], "a", "b", Bottom), Some(cols(&[&["a", "b"]])));
        assert_eq!(
            put(&[&["a"], &["b"]], "b", "c", Top),
            Some(cols(&[&["a"], &["c", "b"]]))
        );
        assert_eq!(put(&[&["a"], &["b"]], "b", "c", Center), Some(cols(&[&["a"], &["c"]])));
    }

    #[test]
    fn a_grid_grows_past_two_columns_and_two_rows() {
        assert_eq!(
            put(&[&["a"], &["b"]], "a", "c", Left),
            Some(cols(&[&["c"], &["a"], &["b"]]))
        );
        assert_eq!(put(&[&["a", "b"]], "a", "c", Bottom), Some(cols(&[&["a", "c", "b"]])));
    }

    #[test]
    fn a_drop_on_itself_or_outside_the_grid_is_none() {
        assert_eq!(put(&[&["a"]], "a", "a", Right), None);
        assert_eq!(put(&[&["a"]], "x", "b", Right), None);
    }

    #[test]
    fn a_session_already_in_the_grid_moves_and_swaps_at_the_centre() {
        assert_eq!(put(&[&["a"], &["b"]], "a", "b", Bottom), Some(cols(&[&["a", "b"]])));
        assert_eq!(
            put(&[&["a", "b"], &["c"]], "c", "a", Center),
            Some(cols(&[&["c", "b"], &["a"]]))
        );
        assert_eq!(put(&[&["a"], &["b"]], "b", "a", Center), Some(cols(&[&["b"], &["a"]])));
    }

    #[test]
    fn a_drop_says_what_it_would_do_and_nothing_where_nothing_would_happen() {
        let groups = [group(1, &[&["a", "b"], &["c"]])];
        for (anchor, region, says) in [
            ("x", Right, Some("Open on the right")),
            ("x", Center, None),
            ("c", Center, Some("Replace")),
            ("c", Top, Some("Open above")),
            ("a", Bottom, Some("Open below")),
            ("a", Left, Some("Open on the left")),
        ] {
            assert_eq!(drop_label(&groups, anchor, "y", region), says, "{anchor} {region:?}");
        }
        assert_eq!(drop_label(&groups, "x", "x", Right), None);
    }

    #[test]
    fn a_pane_already_in_a_grid_moves_and_says_nothing_where_it_sits() {
        let groups = [group(1, &[&["a", "b"], &["c"]])];
        assert_eq!(drop_label(&groups, "c", "a", Center), Some("Swap"));
        assert_eq!(drop_label(&groups, "c", "a", Top), Some("Move above"));
        assert_eq!(drop_label(&groups, "b", "a", Top), None);
        assert_eq!(drop_label(&groups, "a", "b", Bottom), None);
        assert_eq!(drop_label(&[group(1, &[&["a"], &["b"]])], "b", "a", Left), None);

        let two = [group(1, &[&["a"], &["b"]]), group(2, &[&["c"], &["d"]])];
        assert_eq!(drop_label(&two, "a", "c", Right), Some("Move to the right"));
        assert_eq!(drop_label(&two, "a", "c", Center), Some("Replace"));
    }

    #[test]
    fn the_empty_view_opens_whole_whatever_the_region() {
        assert_eq!(drop_label(&[], EMPTY_VIEW, "y", Center), Some("Open"));
        assert_eq!(drop_label(&[], EMPTY_VIEW, "y", Left), Some("Open"));
    }

    #[test]
    fn a_drop_beside_a_single_view_makes_a_group_and_a_centre_one_does_not() {
        let made = open_beside(&[], "a", "b", Right, Some("work"));
        assert_eq!(
            made,
            [Split {
                space: Some("work".into()),
                ..group(1, &[&["a"], &["b"]])
            }]
        );
        let groups = [group(1, &[&["b"], &["c"]])];
        assert_eq!(open_beside(&groups, "a", "b", Center, None), groups);
    }

    #[test]
    fn a_drop_builds_on_the_anchors_group() {
        let open = |groups: &[Split], anchor, dropped, region| open_beside(groups, anchor, dropped, region, None);
        assert_eq!(
            open(&[group(1, &[&["a"], &["b"]])], "b", "c", Bottom),
            [group(1, &[&["a"], &["b", "c"]])]
        );
        let full = [group(1, &[&["a", "b"], &["c", "d"]])];
        assert_eq!(
            open(&full, "a", "e", Bottom),
            [group(1, &[&["a", "e", "b"], &["c", "d"]])]
        );
        assert_eq!(
            open(&full, "a", "e", Left),
            [group(1, &[&["e"], &["a", "b"], &["c", "d"]])]
        );
        assert_eq!(open(&[group(3, &[&["a"], &["b"]])], "c", "d", Right)[1].id, 4);
    }

    #[test]
    fn a_session_leaves_its_old_group_which_dissolves_at_one_member() {
        let groups = [group(1, &[&["a"], &["b"]]), group(2, &[&["c"], &["d"]])];
        assert_eq!(
            open_beside(&groups, "c", "a", Top, None),
            [group(2, &[&["a", "c"], &["d"]])]
        );
    }

    #[test]
    fn a_group_in_another_space_is_left_alone_and_loses_the_anchor() {
        let work = |columns| Split {
            space: Some("work".into()),
            ..group(1, columns)
        };
        assert_eq!(
            open_beside(&[work(&[&["a", "b"], &["c"]])], "a", "d", Right, None),
            [work(&[&["b"], &["c"]]), group(2, &[&["a"], &["d"]])]
        );
    }

    #[test]
    fn closing_a_pane_drops_an_emptied_column_and_a_group_of_one() {
        assert_eq!(
            close_pane(&[group(1, &[&["a", "b"], &["c"]])], "c"),
            [group(1, &[&["a", "b"]])]
        );
        assert!(close_pane(&[group(1, &[&["a"], &["b"]])], "b").is_empty());
    }

    #[test]
    fn pruning_drops_the_missing_and_says_when_nothing_changed() {
        assert_eq!(
            prune(&[group(1, &[&["a"], &["b"]])], &HashSet::from(["a", "b", "c"])),
            None
        );
        let groups = [group(1, &[&["a", "b"], &["c"]]), group(2, &[&["d"], &["e"]])];
        assert_eq!(
            prune(&groups, &HashSet::from(["a", "c", "d"])),
            Some(vec![group(1, &[&["a"], &["c"]])])
        );
    }

    #[test]
    fn members_read_down_and_panes_read_across() {
        let grid = group(1, &[&["a", "c"], &["b", "d"]]);
        assert_eq!(grid.members().collect::<Vec<_>>(), ["a", "c", "b", "d"]);
        for (columns, order) in [
            (&[&["a", "b"][..], &["c", "d"]][..], &["a", "c", "b", "d"][..]),
            (
                &[&["a", "b", "c"], &["d", "e", "f"], &["g", "h", "i"]],
                &["a", "d", "g", "b", "e", "h", "c", "f", "i"],
            ),
            (&[&["a", "b"], &["c"]], &["a", "c", "b"]),
            (&[&["a"], &["b", "c", "d"]], &["a", "b", "c", "d"]),
            (&[&["a", "b"]], &["a", "b"]),
            (&[&["a"], &["b"]], &["a", "b"]),
        ] {
            assert_eq!(group(1, columns).pane_order(), order);
        }
    }

    const ARRIVING: ViewMove = ViewMove {
        from_chat: true,
        to_chat: false,
        key_moved: false,
        enabled: true,
        open: true,
        claimed: false,
    };
    const LEAVING: ViewMove = ViewMove {
        from_chat: false,
        to_chat: true,
        claimed: true,
        ..ARRIVING
    };

    #[test]
    fn a_full_width_view_hides_the_pane_and_gives_it_back() {
        assert_eq!(panel_move(ARRIVING), Some(PanelMove::Hide));
        assert_eq!(panel_move(LEAVING), Some(PanelMove::Restore));
        // Its session reached on another view.
        let switched = ViewMove {
            key_moved: true,
            ..LEAVING
        };
        assert_eq!(panel_move(switched), Some(PanelMove::Restore));
    }

    #[test]
    fn a_move_that_is_neither_arriving_nor_leaving_does_nothing() {
        let between = ViewMove {
            from_chat: false,
            ..ARRIVING
        };
        for (still, why) in [
            (between, "opened beside the page"),
            (
                ViewMove {
                    open: false,
                    claimed: true,
                    ..between
                },
                "one view off Chat to another",
            ),
            (
                ViewMove {
                    key_moved: true,
                    ..ARRIVING
                },
                "a session switch",
            ),
            (
                ViewMove {
                    claimed: false,
                    ..LEAVING
                },
                "another session's claim",
            ),
            (
                ViewMove {
                    open: false,
                    claimed: true,
                    ..ARRIVING
                },
                "nothing to hide",
            ),
            (
                ViewMove {
                    enabled: false,
                    ..ARRIVING
                },
                "the setting is off",
            ),
        ] {
            assert_eq!(panel_move(still), None, "{why}");
        }
    }
}

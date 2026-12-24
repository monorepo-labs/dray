//! `lib/splitPanes.test.ts` and `lib/dragSession.test.ts`, case for case, and
//! what the row and the grid make of them.

use ui_base::store::split::Region;

use crate::panes::{Group, Panes, Side, room_for, target};
use crate::row::{self, lead_for, splittable};
use crate::session::region_at;

fn group(lead: &str, keys: &[&str]) -> Group {
    Group {
        lead: lead.into(),
        keys: keys.iter().map(|k| k.to_string()).collect(),
    }
}

#[test]
fn grows_a_group_at_either_end_a_tab_in_one_group_at_a_time() {
    let mut panes = Panes::default();
    panes.add("s1", "chat", "page:1", Side::Right);
    panes.add("s1", "chat", "changes", Side::Left);
    assert_eq!(panes.groups("s1"), [group("chat", &["changes", "chat", "page:1"])]);
    panes.add("s1", "file:a", "page:1", Side::Right);
    assert_eq!(
        panes.groups("s1"),
        [
            group("chat", &["changes", "chat"]),
            group("file:a", &["file:a", "page:1"])
        ]
    );
}

#[test]
fn draws_panes_for_the_lit_group_alone() {
    let mut panes = Panes::default();
    panes.add("s2", "chat", "page:1", Side::Right);
    panes.add("s2", "file:a", "changes", Side::Right);
    assert!(panes.split_panes("s2").is_empty());
    panes.light("s2", Some("file:a".into()));
    assert_eq!(panes.split_panes("s2"), ["changes"]);
}

#[test]
fn dissolves_a_group_left_with_one_tab_and_hands_a_lost_lead_on() {
    let mut panes = Panes::default();
    panes.add("s3", "chat", "page:1", Side::Right);
    panes.remove("s3", "page:1");
    assert!(panes.groups("s3").is_empty());
    panes.add("s3", "page:1", "page:2", Side::Right);
    panes.add("s3", "page:1", "changes", Side::Right);
    panes.prune("s3", |key| key != "page:1");
    assert_eq!(panes.groups("s3"), [group("page:2", &["page:2", "changes"])]);
}

#[test]
fn moves_a_card_inside_its_group_the_lead_staying_the_lead() {
    let mut panes = Panes::default();
    panes.add("s5", "chat", "page:1", Side::Right);
    panes.add("s5", "chat", "changes", Side::Right);
    panes.move_in("s5", "chat", "chat", 2);
    assert_eq!(panes.groups("s5"), [group("chat", &["page:1", "changes", "chat"])]);
}

#[test]
fn takes_a_picks_own_files_out_of_the_row_with_it_never_the_leads() {
    let mut panes = Panes::default();
    panes.add("s4", "chat", "pick:7", Side::Right);
    assert!(panes.is_split("s4", "pickfile:7:/a/b.ts"));
    assert!(!panes.is_split("s4", "pickfile:70:/a/b.ts"));
    assert!(!panes.is_split("s4", "chat"));
}

#[test]
fn a_card_added_beside_dragged_ones_makes_them_equal_again() {
    let mut panes = Panes::default();
    panes.add("s", "chat", "changes", Side::Right);
    panes.set_weights("s", [("chat".into(), 700.0), ("changes".into(), 300.0)]);
    panes.add("s", "chat", "file:a", Side::Right);
    let weights = ["chat", "changes", "file:a"].map(|k| panes.weight("s", k));
    assert_eq!(weights, [1.0, 1.0, 1.0]);
}

#[test]
fn maps_the_middle_to_centre_and_each_edge_band_to_its_side() {
    for (x, y, region) in [
        (50.0, 50.0, Region::Center),
        (10.0, 50.0, Region::Left),
        (90.0, 50.0, Region::Right),
        (50.0, 10.0, Region::Top),
        (50.0, 90.0, Region::Bottom),
    ] {
        assert_eq!(region_at(x, y, 100.0, 100.0), region, "{x} {y}");
    }
}

#[test]
fn gives_a_corner_to_the_nearer_edge() {
    assert_eq!(region_at(5.0, 20.0, 100.0, 100.0), Region::Left);
    assert_eq!(region_at(20.0, 95.0, 100.0, 100.0), Region::Bottom);
}

#[test]
fn a_drop_needs_room_for_every_card_at_its_floor() {
    assert_eq!(room_for(["chat", "changes"]), 360.0 + 320.0 + 6.0);
    assert_eq!(room_for(["file:a", "task:b", "chat"]), 320.0 + 360.0 + 360.0 + 12.0);
    let host = [200.0, 40.0, 800.0, 600.0];
    assert_eq!(target([599.0, 300.0], host, 686.0), Some((Side::Left, true)));
    assert_eq!(target([601.0, 300.0], host, 900.0), Some((Side::Right, false)));
    assert_eq!(target([601.0, 20.0], host, 686.0), None, "over the row");
}

#[test]
fn what_can_be_split_out() {
    let pages = cfg!(any(target_os = "macos", target_os = "windows"));
    for (key, can) in [
        ("changes", true),
        ("file:/a", true),
        ("task:x", true),
        ("pick:1", true),
        ("pickfile:1:/a", true),
        ("page:1", pages),
        ("chat", false),
        ("files", false),
        ("blank:1", false),
        ("terminal", false),
        ("subagent:1", false),
    ] {
        assert_eq!(splittable(key, false), can, "{key}");
        assert!(!splittable(key, true), "{key}");
    }
}

#[test]
fn a_tab_dragged_out_joins_the_lit_one_or_its_neighbour() {
    let row = |lit: &str| ["chat", "changes", "file:a"].map(|k| (k, k == lit)).to_vec();
    let lead = |tabs: Vec<(&'static str, bool)>, key| lead_for(&tabs, key);
    assert_eq!(lead(row("chat"), "file:a"), Some("chat"));
    assert_eq!(lead(row("file:a"), "file:a"), Some("changes"), "the one before");
    assert_eq!(lead(row("changes"), "changes"), Some("chat"));
    assert_eq!(lead(vec![("changes", true), ("chat", false)], "changes"), Some("chat"));
    assert_eq!(lead(vec![("changes", true)], "changes"), None, "alone");
    let blank = vec![("blank:1", true), ("changes", false)];
    assert_eq!(lead(blank, "changes"), None);
}

#[test]
fn a_lead_without_a_tab_hands_its_group_on() {
    let tab = |key: &str| row::Tab {
        key: key.into(),
        icon: rune::el(),
        label: key.into(),
        active: false,
        closes: true,
        prefetch: None,
    };
    let mut app = ui_base::App::with_parts(&[]);
    let panes = &mut app.part_mut::<crate::Splits>().panes;
    panes.add("s", "pick:1", "task:a", Side::Right);
    panes.add("s", "pick:1", "task:b", Side::Right);
    // Its files hold its place, so the stand-in alone still names it.
    let tabs = [tab("chat"), tab("pickfile:1:/a"), tab("task:a"), tab("task:b")];
    assert!(row::sync(&mut app, "s", &tabs, &[tab("pick:1")], true));
    let held = crate::of(&app).unwrap().panes.groups("s").to_vec();
    assert_eq!(held, [group("task:a", &["task:a", "task:b"])]);
}

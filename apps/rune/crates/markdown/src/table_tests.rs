use super::{columns, rows, words};
use crate::tree::{Node, Paths, parse};

fn table(source: &str) -> crate::tree::Element {
    let nodes = parse(source, Paths::Off, false);
    let found = nodes.iter().find(|n| n.is("table")).and_then(Node::el);
    found.expect("a table").clone()
}

#[test]
fn a_copy_reads_the_words_and_not_the_marks() {
    let table = table("| A | B |\n|---|---|\n| **one**  two | `x\\|y` |\n| [three](https://a.b) | |\n");
    assert_eq!(words(&table), [["A", "B"], ["one two", "x|y"], ["three", ""]]);
}

#[test]
fn only_a_body_has_the_lighter_rules() {
    let table = table("| A |\n|---|\n| 1 |\n| 2 |\n");
    let bodies: Vec<bool> = rows(&table).iter().map(|line| line.body).collect();
    assert_eq!(bodies, [false, true, true]);
}

fn wide(rows: &[Vec<(usize, f32)>]) -> Vec<f32> {
    columns(|| rows.iter())
}

#[test]
fn a_column_is_as_wide_as_its_widest_cell() {
    let rows = [vec![(1, 40.0), (1, 90.0)], vec![(1, 60.0), (1, 20.0)]];
    assert_eq!(wide(&rows), [60.0, 90.0]);
}

#[test]
fn a_cell_over_two_columns_asks_only_for_what_they_lack() {
    let narrow = vec![(1, 40.0), (1, 60.0)];
    assert_eq!(wide(&[vec![(2, 80.0)], narrow.clone()]), [40.0, 60.0]);
    assert_eq!(wide(&[vec![(2, 120.0)], narrow]), [50.0, 70.0]);
}

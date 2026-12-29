use super::TableFormat::*;
use super::*;

fn rows() -> Vec<Vec<&'static str>> {
    vec![vec!["Theme", "Note"], vec!["Rosé Pine", "Muted, low-chroma"]]
}

#[test]
fn writes_markdown_with_a_delimiter_row() {
    assert_eq!(
        serialize_table(&rows(), Markdown),
        "| Theme | Note |\n| --- | --- |\n| Rosé Pine | Muted, low-chroma |"
    );
}

#[test]
fn escapes_a_pipe_in_a_markdown_cell() {
    assert_eq!(serialize_table(&[vec!["a|b"]], Markdown), "| a\\|b |\n| --- |");
}

#[test]
fn quotes_a_csv_field_holding_the_delimiter_and_doubles_quotes() {
    assert_eq!(
        serialize_table(&[vec!["a,b", "say \"hi\"", "plain"]], Csv),
        "\"a,b\",\"say \"\"hi\"\"\",plain"
    );
}

#[test]
fn joins_tsv_with_tabs() {
    assert_eq!(
        serialize_table(&rows(), Tsv),
        "Theme\tNote\nRosé Pine\tMuted, low-chroma"
    );
}

#[test]
fn answers_empty_for_no_rows() {
    for format in [Markdown, Csv, Tsv] {
        assert_eq!(serialize_table::<&str>(&[], format), "");
    }
}

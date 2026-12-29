//! A rendered table's rows as text, for its copy menu (`lib/markdownTable.ts`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableFormat {
    Markdown,
    Csv,
    Tsv,
}

/// `rows`, the header first, in `format`. Empty for no rows.
pub fn serialize_table<S: AsRef<str>>(rows: &[Vec<S>], format: TableFormat) -> String {
    match format {
        TableFormat::Markdown => to_markdown(rows),
        TableFormat::Csv => to_delimited(rows, ','),
        TableFormat::Tsv => to_delimited(rows, '\t'),
    }
}

fn to_markdown<S: AsRef<str>>(rows: &[Vec<S>]) -> String {
    let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let row = |row: &Vec<S>| line(row.iter().map(|c| c.as_ref().replace('|', "\\|")).collect());
    let Some((head, body)) = rows.split_first() else {
        return String::new();
    };
    let mut out = vec![row(head), line(head.iter().map(|_| "---".into()).collect())];
    out.extend(body.iter().map(row));
    out.join("\n")
}

/// Quotes a field only where it holds this format's own delimiter, a quote or a
/// newline: a comma is ordinary text in TSV.
fn to_delimited<S: AsRef<str>>(rows: &[Vec<S>], sep: char) -> String {
    let field = |cell: &S| {
        let cell = cell.as_ref();
        if cell.contains(['"', '\n', sep]) {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell.to_string()
        }
    };
    let row = |row: &Vec<S>| row.iter().map(field).collect::<Vec<_>>().join(&sep.to_string());
    rows.iter().map(row).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests;

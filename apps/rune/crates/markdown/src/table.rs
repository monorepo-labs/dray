//! A table and its copy control (`MarkdownTable.tsx`).

use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rune::{Align, Color, Curve, El, Side, TextStyle, Tx, col, el, icon, row, text};
use rune_kit_core::{ScrollBar, ScrollBarStyle};
use ui_base::{App, Part, Place};
use ui_icons::lucide;
use ui_kit::{Button, SHADOW_MD, Size, Variant, shadows};
use ui_text::table::{TableFormat, serialize_table};
use ui_theme::{Theme, fade, radius};

use crate::pieces::{Asked, GROUP};
use crate::render::{self, Copying, Draw, stack};
use crate::run::Ink;
use crate::state::{self, Menu, Reading};
use crate::tree::{Element, Node};

/// In menu order. Markdown first, since the button itself copies that.
const FORMATS: [(TableFormat, &str); 3] = [
    (TableFormat::Markdown, "Markdown"),
    (TableFormat::Csv, "CSV"),
    (TableFormat::Tsv, "TSV"),
];

const PAD: (f32, f32) = (16.0, 8.0);
/// No column's words run wider than this.
const CAP: f32 = 448.0;

struct Cell {
    el: El,
    /// How many columns it lies over.
    span: usize,
    width: f32,
}

struct Row {
    cells: Vec<Cell>,
    head: bool,
    /// The lighter rule under it, which only a body's rows have.
    ruled: bool,
}

/// Rows drawn together, as one piece.
struct Group<'e> {
    name: String,
    lines: &'e [Line<'e>],
    version: Option<u64>,
    asked: Rc<Asked>,
    /// Where they had to be drawn to be measured.
    drawn: Option<Vec<Row>>,
}

/// A row of the text, and the part of the table it is in.
struct Line<'e> {
    row: &'e Element,
    body: bool,
    align: Option<&'e str>,
}

/// A table's rows in the order they are drawn.
fn rows(table: &Element) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    for part in table.kids.iter().filter_map(Node::el) {
        match part.tag.as_str() {
            "tr" => out.push(Line {
                row: part,
                body: true,
                align: part.attr("align"),
            }),
            "thead" | "tbody" | "tfoot" => {
                let rows = part.kids.iter().filter_map(Node::el).filter(|e| e.tag == "tr");
                out.extend(rows.map(|row| Line {
                    row,
                    body: part.tag == "tbody",
                    align: row.attr("align").or(part.attr("align")),
                }));
            }
            _ => {}
        }
    }
    out
}

fn cells_of(row: &Element) -> impl Iterator<Item = &Element> {
    let cells = row.kids.iter().filter_map(Node::el);
    cells.filter(|e| matches!(e.tag.as_str(), "td" | "th"))
}

/// What a copy reads: each cell's words, its white space collapsed.
pub fn words(table: &Element) -> Vec<Vec<String>> {
    let cell = |e: &Element| {
        let text: String = e.kids.iter().map(Node::text).collect();
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    rows(table)
        .into_iter()
        .map(|line| cells_of(line.row).map(cell).collect())
        .collect()
}

impl Draw<'_> {
    /// `table`, scrolling sideways where its columns outgrow the message.
    pub fn table(&self, table: &Element, ink: Ink) -> El {
        let id = self.next();
        let lines = rows(table);
        let groups: Vec<_> = lines.chunks(GROUP).map(|lines| self.group(lines, ink)).collect();
        let asked = || groups.iter().flat_map(|g| g.asked.iter());
        let widths = columns(asked);
        self.widen(|| widths.iter().sum::<f32>() + 2.0);
        let pieces = groups.into_iter().map(|group| {
            let version = group.version.map(|version| {
                let mut hash = std::hash::DefaultHasher::new();
                version.hash(&mut hash);
                widths.iter().for_each(|w| w.to_bits().hash(&mut hash));
                hash.finish()
            });
            let name = group.name.clone();
            self.piece(name, version, || {
                let rows = group.drawn.unwrap_or_else(|| self.table_rows(group.lines, ink));
                col().w_full().children(self.set(rows, &widths))
            })
        });
        let total: f32 = widths.iter().sum();
        let body = col().w(total).min_w_frac(1.0).children(pieces.collect::<Vec<_>>());
        let thumb = fade(self.look.c.muted_foreground, 0.35);
        let scroll = self
            .scroller(&id, false)
            .scroll_x()
            .child(body)
            .scroll_bar_styled(ScrollBarStyle::table_overlay(thumb, thumb).horizontal());
        let words = Rc::new(words(table));
        // A menu already up copies the table as it now stands.
        let mut hash = std::hash::DefaultHasher::new();
        words.hash(&mut hash);
        let (own, fresh) = (id.clone(), words.clone());
        let news = el()
            .key(format!("{id}/words/{}", hash.finish()))
            .pin(Some(0.0), Some(0.0), None, None)
            .on_mount(move |app: &mut App, tx: &mut Tx| {
                match app.part_mut::<Reading>().menu.as_mut().filter(|m| m.id == own) {
                    Some(menu) => menu.cells.clone_from(&fresh),
                    None => tx.live_only(),
                }
            });
        col()
            .key(id.clone())
            .w_full()
            .role("table")
            .hover_group()
            .child(scroll)
            .child(self.copy_table(&id, words))
            .child(news)
            .child(self.placed(&id))
    }

    /// Some of a table's rows, and what each asks of its columns. Measuring a cell
    /// costs as much as laying it out, so rows seen before are not drawn for it.
    fn group<'e>(&self, lines: &'e [Line<'e>], ink: Ink) -> Group<'e> {
        let name = self.names.next();
        let steady = lines.iter().all(|l| self.steady_all(&l.row.kids));
        let version = steady.then(|| {
            let mut hash = std::hash::DefaultHasher::new();
            self.stamp(ink).hash(&mut hash);
            for line in lines {
                (line.row, line.body, line.align).hash(&mut hash);
            }
            hash.finish()
        });
        let mut drawn = None;
        let asked = self.asked(version, || {
            let rows = self.names.within(&name, || self.table_rows(lines, ink));
            let asked = rows.iter().map(|r| r.cells.iter().map(|c| (c.span, c.width)).collect());
            let asked = asked.collect();
            drawn = Some(rows);
            asked
        });
        Group {
            name,
            lines,
            version,
            asked,
            drawn,
        }
    }

    fn table_rows(&self, lines: &[Line], ink: Ink) -> Vec<Row> {
        lines.iter().map(|line| self.table_row(line, ink)).collect()
    }

    /// `rows` with their cells as wide as their columns.
    fn set(&self, rows: Vec<Row>, widths: &[f32]) -> Vec<El> {
        let c = &self.look.c;
        let lines = rows.into_iter().map(|line| {
            let mut at = 0;
            let cells = line.cells.into_iter().map(|cell| {
                let span = at..(at + cell.span).min(widths.len());
                at = span.end;
                let width: f32 = widths[span].iter().sum();
                let rule = fade(c.border, 0.6);
                // Spare room is shared in proportion to what each column asked for.
                let cell = col()
                    .grow(width)
                    .flex_basis(width)
                    .px(PAD.0)
                    .py(PAD.1)
                    .role(if line.head { "columnheader" } else { "cell" })
                    .child(cell.el);
                let cell = if line.head { cell.justify_center() } else { cell };
                // The rule stands under the words' own padding, not in it.
                let cell = cell.pb(PAD.1 + 1.0);
                if line.head {
                    cell.border_sides([0.0, 0.0, 1.0, 0.0], rule)
                } else {
                    cell
                }
            });
            let row = row()
                .w_full()
                .items_stretch()
                .role("row")
                .children(cells.collect::<Vec<_>>());
            if line.ruled {
                row.border_sides([0.0, 0.0, 1.0, 0.0], fade(c.border, 0.3))
            } else {
                row
            }
        });
        lines.collect()
    }

    fn table_row(&self, line_of: &Line, ink: Ink) -> Row {
        let mut line = Row {
            cells: Vec::new(),
            head: false,
            ruled: line_of.body,
        };
        for cell in cells_of(line_of.row) {
            let head = cell.tag == "th";
            line.head |= head;
            let ink = Ink {
                weight: if head { 600.0 } else { ink.weight },
                align: match cell.attr("align").or(line_of.align.filter(|_| !head)) {
                    Some("center") => Align::Center,
                    Some("right") => Align::End,
                    Some(_) => Align::Start,
                    // A heading says its own side; any other cell takes its row's.
                    None if head => Align::Start,
                    None => ink.align,
                },
                ..ink
            };
            let outer = self.widest.replace(0.0);
            let first = line.cells.is_empty();
            let place = render::Place {
                room: CAP,
                column: true,
                cell: true,
                indent: 0.0,
                ..self.place.get()
            };
            let blocks = self.within(place, || self.flow_other(&cell.kids, ink, Copying::Cell { first }));
            let blocks = stack(blocks);
            let width = self.widest.replace(outer).min(CAP);
            let empty = blocks.rows.is_empty();
            let el = col()
                .w_full()
                .max_w(CAP)
                .pt(blocks.top)
                .pb(blocks.bottom)
                .min_h(if empty { 0.0 } else { self.font.line_height })
                .children(blocks.rows);
            line.cells.push(Cell {
                el,
                span: cell
                    .attr("colspan")
                    .and_then(|n| n.trim().parse().ok())
                    .unwrap_or(1)
                    .clamp(1, 64),
                // A hair over, or rounding wraps the last word of the widest cell.
                width: (width + 0.5).ceil() + 2.0 * PAD.0,
            });
        }
        line
    }

    fn copy_table(&self, id: &str, cells: Rc<Vec<Vec<String>>>) -> El {
        let copied = FORMATS
            .iter()
            .any(|(f, _)| self.reading.is_some_and(|r| r.is_copied(&copy_id(id, *f))));
        let (menu, key, near) = (id.to_string(), id.to_string(), id.to_string());
        let under = id.to_string();
        let (over, within) = (cells.clone(), cells.clone());
        let button = Button::new(format!("{id}/copy"))
            .name("Copy table")
            .icon(if copied { &lucide::CHECK } else { &lucide::COPY })
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .build(self.look)
            .on_press(move |app: &mut App, tx: &mut Tx| copy(app, &key, &cells, TableFormat::Markdown, tx));
        el().key(format!("{id}/copying"))
            .pin(None, Some(0.0), Some(0.0), None)
            .group_opacity(0.0, 1.0)
            .group_focus_within(format!("{id}/copying"))
            .group_motion(Curve::ease_in_out(0.15), Curve::ease_in_out(0.15))
            .child(button)
            // The open menu is laid over the window, and scrolls along only when drawn again.
            .on_layout_tx(move |app: &mut App, _, tx: &mut Tx| {
                let menu = app.part::<Reading>().and_then(|r| r.menu.as_ref());
                if menu.is_none_or(|m| m.id != under) {
                    tx.live_only();
                }
            })
            .on_hover_change(move |app: &mut App, on, _: &mut Tx| hold_menu(app, &menu, Hold::Over(on), &over))
            .on_focus_within_change(move |app: &mut App, on, _: &mut Tx| {
                hold_menu(app, &near, Hold::Within(on), &within)
            })
    }
}

/// How wide each column asks to be.
fn columns<'a, I: Iterator<Item = &'a Vec<(usize, f32)>>>(rows: impl Fn() -> I) -> Vec<f32> {
    let count = rows()
        .map(|cells| cells.iter().map(|(span, _)| span).sum())
        .max()
        .unwrap_or(0);
    let mut widths = vec![0.0f32; count];
    // One over several columns only asks for what they don't already have.
    for wide in [false, true] {
        for cells in rows() {
            let mut at = 0;
            for (over, width) in cells {
                let span = at..at + over;
                at = span.end;
                if (*over > 1) != wide {
                    continue;
                }
                let short = width - widths[span.clone()].iter().sum::<f32>();
                if short > 0.0 {
                    let share = short / span.len() as f32;
                    widths[span].iter_mut().for_each(|w| *w += share);
                }
            }
        }
    }
    widths
}

fn copy_id(table: &str, format: TableFormat) -> String {
    format!("{table}/{format:?}")
}

fn copy(app: &mut App, table: &str, cells: &[Vec<String>], format: TableFormat, tx: &mut Tx) {
    state::copy(app, table, &copy_id(table, format), serialize_table(cells, format), tx);
}

/// What keeps a menu up, coming or going.
#[derive(Clone, Copy)]
enum Hold {
    Over(bool),
    Within(bool),
}

/// Shows the formats while the pointer or the focus is on the button or on them.
fn hold_menu(app: &mut App, id: &str, hold: Hold, cells: &[Vec<String>]) {
    let menu = &mut app.part_mut::<Reading>().menu;
    let (Hold::Over(on) | Hold::Within(on)) = hold;
    if menu.as_ref().is_none_or(|m| m.id != id) {
        if !on {
            return;
        }
        *menu = Some(Menu {
            id: id.into(),
            cells: cells.to_vec(),
            over: false,
            within: false,
        });
    }
    if let Some(open) = menu {
        match hold {
            Hold::Over(on) => open.over = on,
            Hold::Within(on) => open.within = on,
        }
        if !open.over && !open.within {
            *menu = None;
        }
    }
}

/// Floats a table's open copy menu. Not where the table is drawn: the rows of a
/// chat are, after the window's menus have been, and it would come a frame late.
pub struct TableMenu;

impl Part for TableMenu {
    fn id(&self) -> &'static str {
        "table-menu"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let reading = app.part::<Reading>().filter(|_| matches!(place, Place::Overlay))?;
        let Menu { id, cells, .. } = reading.menu.as_ref()?;
        let menu = menu(app.look(), id, cells, reading);
        app.float(|layer| layer.push(menu));
        None
    }
}

const ROW: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

fn menu(look: &Theme, id: &str, cells: &[Vec<String>], reading: &Reading) -> El {
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let rows = FORMATS.map(|(format, label)| {
        let copied = reading.is_copied(&copy_id(id, format));
        let (table, cells) = (id.to_string(), cells.to_vec());
        let glyph = if copied {
            icon(&lucide::CHECK, 14.0)
        } else {
            icon(&lucide::COPY, 14.0).opacity(0.6)
        };
        row()
            .key(format!("{id}/{label}"))
            .w_full()
            .items_center()
            .gap(6.0)
            .px(6.0)
            .py(4.0)
            .radius(radius::MD)
            .role("button")
            .cursor(rune::Cursor::Pointer)
            .hover_fill(look.var("--accent"))
            .child(glyph.color(ink))
            .child(text(label).font(ROW).color(ink))
            .on_press(move |app: &mut App, tx: &mut Tx| copy(app, &table, &cells, format, tx))
    });
    let sheet = shadows(col(), SHADOW_MD)
        .min_w(144.0)
        .padding(4.0)
        .radius(radius::LG)
        .fill(c.popover)
        .outline(1.0, 0.0, fade(c.foreground, 0.1))
        .children(rows);
    let sheet = if c.popover.a < 1.0 {
        sheet.backdrop_blur(24.0)
    } else {
        sheet
    };
    let (open, near) = (id.to_string(), id.to_string());
    let (over, within) = (cells.to_vec(), cells.to_vec());
    // Padding, not a gap, or the pointer would leave on its way down.
    col()
        .key(format!("{id}/formats"))
        .fill(Color::TRANSPARENT)
        // React's button stands on a line of text, which is taller than its 22px.
        .pt(4.0 + ui_theme::type_::CHAT.line_height - 22.0)
        .anchored(format!("{id}/copy"), Side::Bottom, Align::End, 0.0)
        .child(sheet)
        .on_hover_change(move |app: &mut App, on, _: &mut Tx| hold_menu(app, &open, Hold::Over(on), &over))
        .on_focus_within_change(move |app: &mut App, on, _: &mut Tx| hold_menu(app, &near, Hold::Within(on), &within))
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;

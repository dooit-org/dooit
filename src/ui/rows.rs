//! Laying out one tree row as columns
//!
//! One space at each edge and between columns; every column but the
//! description has a fixed width, and the description takes what's left,
//! wrapping onto more lines when it doesn't fit.

use ratatui::layout::Alignment;
use ratatui::text::{Line, Span};

use crate::ui::wrap::wrap;

#[derive(Clone, Debug)]
pub struct Cell {
    /// A centred line (`Line::centered`) is centred in its column
    pub line: Line<'static>,
    /// `None` takes the remaining width
    pub width: Option<usize>,
}

impl Cell {
    pub fn fixed(line: impl Into<Line<'static>>, width: usize) -> Self {
        let line = line.into();
        Cell {
            line,
            width: Some(width),
        }
    }

    pub fn fill(line: impl Into<Line<'static>>) -> Self {
        let line = line.into();
        Cell { line, width: None }
    }
}

/// Lays the cells out across `width` columns; one `Line` per screen line
pub fn layout_row(cells: &[Cell], width: usize) -> Vec<Line<'static>> {
    let fixed: usize = cells.iter().filter_map(|c| c.width).sum();
    // 0 in a very narrow pane: the description doesn't show at all
    let fill = width.saturating_sub(fixed + cells.len() + 1);
    let columns: Vec<(usize, Vec<Line<'static>>)> = cells
        .iter()
        .map(|cell| match cell.width {
            Some(w) => (w, vec![cell.line.clone()]),
            None => (fill, wrap(&cell.line, fill)),
        })
        .collect();
    let height = columns.iter().map(|(_, l)| l.len()).max().unwrap_or(1);

    (0..height)
        .map(|row| {
            let mut spans = vec![Span::raw(" ")];
            for (cell, (w, lines)) in cells.iter().zip(&columns) {
                let line = lines.get(row).cloned().unwrap_or_default();
                let free = w.saturating_sub(line.width());
                let left = match cell.line.alignment {
                    Some(Alignment::Center) => free / 2,
                    _ => 0,
                };
                spans.push(Span::raw(" ".repeat(left)));
                spans.extend(line.spans);
                spans.push(Span::raw(" ".repeat(free - left + 1)));
            }
            Line::from(spans)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(Line::to_string).collect()
    }

    #[test]
    fn columns_are_separated_by_one_space() {
        let cells = [
            Cell::fixed("o", 1),
            Cell::fill("Buy milk"),
            Cell::fixed("!1", 2),
        ];
        assert_eq!(text(&layout_row(&cells, 20)), [" o Buy milk      !1 "]);
    }

    #[test]
    fn long_descriptions_wrap_onto_more_lines() {
        let cells = [Cell::fixed("o", 1), Cell::fill("one two three")];
        assert_eq!(
            text(&layout_row(&cells, 12)),
            [" o one two  ", "   three    "]
        );
    }

    #[test]
    fn centred_cells_split_the_free_space() {
        let cells = [Cell::fixed(Line::from("-").centered(), 3)];
        assert_eq!(text(&layout_row(&cells, 5)), ["  -  "]);
    }
}

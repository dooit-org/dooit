//! Laying out one tree row as columns
//!
//! Mirrors the Python version's `Table.grid(expand=True, padding=(0, 1),
//! pad_edge=True)`: one space at each edge and between columns, every column
//! but the description as wide as its widest value, and the description taking
//! what's left (wrapping onto more lines when it doesn't fit; a word wider
//! than the column ends with `…`, as in a Rich table cell).

use ratatui::layout::Alignment;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::ui::wrap::{Overflow, wrap};

#[derive(Clone, Debug)]
pub struct Cell {
    pub line: Line<'static>,
    pub width: CellWidth,
    pub alignment: Alignment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellWidth {
    Fixed(usize),
    /// Takes the remaining width
    Fill,
}

impl Cell {
    pub fn fixed(line: impl Into<Line<'static>>, width: usize) -> Self {
        Cell {
            line: line.into(),
            width: CellWidth::Fixed(width),
            alignment: Alignment::Left,
        }
    }

    pub fn fill(line: impl Into<Line<'static>>) -> Self {
        Cell {
            line: line.into(),
            width: CellWidth::Fill,
            alignment: Alignment::Left,
        }
    }

    pub fn aligned(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }
}

/// Lays the cells out across `width` columns; one `Line` per screen line
pub fn layout_row(cells: &[Cell], width: usize) -> Vec<Line<'static>> {
    let fixed: usize = cells
        .iter()
        .map(|c| match c.width {
            CellWidth::Fixed(w) => w,
            CellWidth::Fill => 0,
        })
        .sum();
    let gaps = cells.len() + 1;
    // can be 0 in a very narrow pane: the description doesn't show at all
    let fill = width.saturating_sub(fixed + gaps);

    // Each cell as a list of lines, already padded to its width
    let columns: Vec<(usize, Vec<Line<'static>>)> = cells
        .iter()
        .map(|cell| {
            let w = match cell.width {
                CellWidth::Fixed(w) => w,
                CellWidth::Fill => fill,
            };
            let line = expand_tabs(&cell.line);
            let lines = match cell.width {
                CellWidth::Fill if w == 0 => vec![Line::default()],
                CellWidth::Fill => wrap(&line, w, Overflow::Ellipsis),
                CellWidth::Fixed(_) => vec![truncate(&line, w)],
            };
            (
                w,
                lines
                    .into_iter()
                    .map(|l| pad(l, w, cell.alignment))
                    .collect(),
            )
        })
        .collect();

    let height = columns
        .iter()
        .map(|(_, l)| l.len())
        .max()
        .unwrap_or(1)
        .max(1);

    (0..height)
        .map(|row| {
            let mut spans = vec![Span::raw(" ")];
            for (w, lines) in &columns {
                match lines.get(row) {
                    Some(line) => spans.extend(line.spans.iter().cloned()),
                    None => spans.push(Span::raw(" ".repeat(*w))),
                }
                spans.push(Span::raw(" "));
            }
            Line::from(spans)
        })
        .collect()
}

/// Turns tabs into spaces up to the next multiple of 8 columns, as Rich does
/// before laying out text
pub fn expand_tabs(line: &Line<'static>) -> Line<'static> {
    if !line.spans.iter().any(|s| s.content.contains('\t')) {
        return line.clone();
    }
    let mut column = 0;
    let spans = line
        .spans
        .iter()
        .map(|span| {
            let mut text = String::new();
            for c in span.content.chars() {
                if c == '\t' {
                    let spaces = 8 - column % 8;
                    text.extend(std::iter::repeat_n(' ', spaces));
                    column += spaces;
                } else {
                    text.push(c);
                    column += c.width().unwrap_or(0);
                }
            }
            Span::styled(text, span.style)
        })
        .collect::<Vec<_>>();
    Line::from(spans).style(line.style)
}

/// Display width of a line
pub fn line_width(line: &Line) -> usize {
    line.width()
}

fn pad(line: Line<'static>, width: usize, alignment: Alignment) -> Line<'static> {
    let used = line.width();
    let free = width.saturating_sub(used);
    let (left, right) = match alignment {
        Alignment::Left => (0, free),
        Alignment::Right => (free, 0),
        Alignment::Center => (free / 2, free - free / 2),
    };
    let mut spans = Vec::with_capacity(line.spans.len() + 2);
    if left > 0 {
        spans.push(Span::raw(" ".repeat(left)));
    }
    spans.extend(line.spans);
    if right > 0 {
        spans.push(Span::raw(" ".repeat(right)));
    }
    Line::from(spans)
}

/// Cuts a line down to `width` columns
pub fn truncate(line: &Line<'static>, width: usize) -> Line<'static> {
    let mut used = 0;
    let mut spans = Vec::new();
    for span in &line.spans {
        let style = line.style.patch(span.style);
        let mut text = String::new();
        for c in span.content.chars() {
            let w = c.width().unwrap_or(0);
            if used + w > width {
                if !text.is_empty() {
                    spans.push(Span::styled(text, style));
                }
                return Line::from(spans);
            }
            used += w;
            text.push(c);
        }
        if !text.is_empty() {
            spans.push(Span::styled(text, style));
        }
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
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
    fn descriptions_longer_than_the_column_end_with_an_ellipsis() {
        // Rich's table cells crop long words instead of folding them
        let cells = [Cell::fill("Space 1")];
        assert_eq!(text(&layout_row(&cells, 3)), [" … ", " 1 "]);
    }

    #[test]
    fn tabs_expand_to_the_next_multiple_of_eight() {
        let line = Line::from(vec![Span::raw("ab\t"), Span::raw("c\td")]);
        assert_eq!(text(&[expand_tabs(&line)]), ["ab      c       d"]);
        let cells = [Cell::fixed("o", 1), Cell::fill("a\tb")];
        assert_eq!(text(&layout_row(&cells, 14)), [" o a       b  "]);
    }

    #[test]
    fn centred_cells_split_the_free_space() {
        let cells = [Cell::fixed("-", 3).aligned(Alignment::Center)];
        assert_eq!(text(&layout_row(&cells, 5)), ["  -  "]);
    }
}

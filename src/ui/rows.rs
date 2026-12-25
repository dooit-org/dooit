//! Laying out one tree row as columns
//!
//! Mirrors the Python version's `Table.grid(expand=True, padding=(0, 1),
//! pad_edge=True)`: one space at each edge and between columns, every column
//! but the description as wide as its widest value, and the description taking
//! what's left (wrapping onto more lines when it doesn't fit).

use ratatui::layout::Alignment;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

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
    let fill = width.saturating_sub(fixed + gaps).max(1);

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
                CellWidth::Fill => wrap(&line, w),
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

/// Word-wraps a styled line to `width` columns, like Rich does
pub fn wrap(line: &Line<'static>, width: usize) -> Vec<Line<'static>> {
    let width = width.max(1);

    // Flatten to styled characters
    let chars: Vec<(char, Style)> = line
        .spans
        .iter()
        .flat_map(|s| {
            let style = line.style.patch(s.style);
            s.content.chars().map(move |c| (c, style))
        })
        .collect();

    let mut lines: Vec<Vec<(char, Style)>> = vec![Vec::new()];
    let mut used = 0;
    let mut i = 0;

    while i < chars.len() {
        // Take the next word (non-spaces) or a single space
        let start = i;
        if chars[i].0 == ' ' {
            i += 1;
        } else {
            while i < chars.len() && chars[i].0 != ' ' {
                i += 1;
            }
        }
        let word = &chars[start..i];
        let word_width: usize = word.iter().map(|(c, _)| c.width().unwrap_or(0)).sum();

        if used + word_width <= width {
            lines.last_mut().unwrap().extend_from_slice(word);
            used += word_width;
            continue;
        }

        // A space at the end of a line is dropped
        if word.len() == 1 && word[0].0 == ' ' {
            lines.push(Vec::new());
            used = 0;
            continue;
        }

        // Words longer than a whole line are split across lines
        if used > 0 {
            lines.push(Vec::new());
            used = 0;
        }
        for &(c, style) in word {
            let w = c.width().unwrap_or(0);
            if used + w > width && used > 0 {
                lines.push(Vec::new());
                used = 0;
            }
            lines.last_mut().unwrap().push((c, style));
            used += w;
        }
    }

    lines
        .into_iter()
        .map(|chars| {
            let mut spans: Vec<Span<'static>> = Vec::new();
            for (c, style) in chars {
                match spans.last_mut() {
                    Some(last) if last.style == style => last.content.to_mut().push(c),
                    _ => spans.push(Span::styled(c.to_string(), style)),
                }
            }
            Line::from(spans)
        })
        .collect()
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
    fn words_longer_than_the_line_are_split() {
        assert_eq!(
            text(&wrap(&Line::from("abcdefgh"), 3)),
            ["abc", "def", "gh"]
        );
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

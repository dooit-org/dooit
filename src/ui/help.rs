//! The help screen (`?`)
//!
//! Laid out like Python's `HelpScreen`: a "Welcome to Dooit!" header in a
//! tall border, the key tables on `background2` under a "Key Bindings" title,
//! and the outro, each 80% of the width and centred, with a margin of one
//! line between them. The whole page is drawn onto a canvas as tall as it
//! needs, and the screen shows a window of it; when it doesn't fit, a
//! scrollbar takes the last column (and the page gets one column narrower),
//! as Textual's screen does. The bar doesn't show beneath it.

use std::iter;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::{App, HelpGroup};
use crate::theme::{TEXTUAL_FOREGROUND, Theme, blend};
use crate::ui::pane::border_label;
use crate::ui::scrollbar::{self, Scroll};
use crate::ui::table::column_widths;
use crate::ui::wrap::{Overflow, wrap, wrap_content};

pub const HEADER: &str = "Welcome to Dooit!";
const TABLE_TITLE: &str = "Key Bindings";

/// Draws the help screen over the whole `area`, and records how far it can
/// scroll
pub fn draw(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(mut help) = app.help else {
        return;
    };
    let groups = app.help_groups();
    let theme = &app.theme;

    let mut width = area.width;
    let mut page = render_page(theme, &groups, width);
    if page.area.height > area.height && width > 1 {
        width -= 1;
        page = render_page(theme, &groups, width);
    }
    let page_height = page.area.height as usize;
    help.max_scroll = page_height.saturating_sub(area.height as usize);
    help.scroll = help.scroll.min(help.max_scroll);
    app.help = Some(help);

    let buffer = frame.buffer_mut();
    let screen = Style::new().bg(theme.background1).fg(TEXTUAL_FOREGROUND);
    buffer.set_style(area, screen);
    for y in 0..area.height.min((page_height - help.scroll) as u16) {
        for x in 0..width {
            buffer[(area.x + x, area.y + y)] = page[(x, help.scroll as u16 + y)].clone();
        }
    }

    if width < area.width {
        let scroll = Scroll {
            virtual_size: page_height,
            window: area.height as usize,
            position: help.scroll,
        };
        let bar = Rect::new(area.right() - 1, area.y, 1, area.height);
        scrollbar::draw(buffer, bar, scroll, theme.background3, theme.primary);
    }
}

/// The whole help page, `width` wide and as tall as it needs
pub fn render_page(theme: &Theme, groups: &[HelpGroup], width: u16) -> Buffer {
    let w = width as usize;
    // Textual: 80% of the width, rounded, less the margin of 1 on each side
    let box_width = ((8 * w + 5) / 10).saturating_sub(2);
    let x = (w.saturating_sub(box_width + 2) / 2 + 1) as u16;

    let header = centred_block(wrap_content(
        &Line::styled(HEADER, Style::new().fg(TEXTUAL_FOREGROUND)),
        box_width.saturating_sub(2),
    ));
    let table = table_lines(theme, groups, box_width.saturating_sub(6));
    let outro = centred_block(outro_lines(theme, box_width));

    let header_y = 1;
    let header_height = header.len() + 2;
    let table_y = header_y + header_height + 1;
    let table_height = table.len() + 4;
    let outro_y = table_y + table_height + 1;
    let height = outro_y + outro.len() + 1;

    let mut page = Buffer::empty(Rect::new(0, 0, width, height as u16));
    page.set_style(
        page.area,
        Style::new().bg(theme.background1).fg(TEXTUAL_FOREGROUND),
    );
    if box_width == 0 {
        return page;
    }
    let box_width = box_width as u16;

    draw_header(
        &mut page,
        theme,
        Rect::new(x, 1, box_width, header_height as u16),
        &header,
    );
    draw_table(
        &mut page,
        theme,
        Rect::new(x, table_y as u16, box_width, table_height as u16),
        &table,
    );
    for (i, line) in outro.iter().enumerate() {
        let left = box_width.saturating_sub(line.width() as u16) / 2;
        page.set_line(x + left, (outro_y + i) as u16, line, box_width - left);
    }
    page
}

/// Pads every line to the widest one, so a block of lines centres as one
/// piece, like Textual's `content-align: center`
fn centred_block(lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    let width = lines.iter().map(Line::width).max().unwrap_or(0);
    lines
        .into_iter()
        .map(|mut line| {
            let pad = width - line.width();
            if pad > 0 {
                line.spans.push(Span::raw(" ".repeat(pad)));
            }
            line
        })
        .collect()
}

/// Textual's `tall` border in `background3`, with the text centred inside
fn draw_header(page: &mut Buffer, theme: &Theme, area: Rect, lines: &[Line<'static>]) {
    let left = Style::new().fg(theme.background1).bg(theme.background3);
    let edge = Style::new().fg(theme.background3).bg(theme.background1);
    let inner = area.width.saturating_sub(2);
    for y in area.top()..area.bottom() {
        page[(area.x, y)].set_symbol("▊").set_style(left);
        if area.width > 1 {
            page[(area.right() - 1, y)].set_symbol("▎").set_style(edge);
        }
        let fill = match y {
            _ if y == area.top() => "▔",
            _ if y == area.bottom() - 1 => "▁",
            _ => continue,
        };
        for x in area.x + 1..area.x + 1 + inner {
            page[(x, y)].set_symbol(fill).set_style(edge);
        }
    }
    for (i, line) in lines.iter().enumerate() {
        let free = inner.saturating_sub(line.width() as u16) / 2;
        page.set_line(area.x + 1 + free, area.y + 1 + i as u16, line, inner - free);
    }
}

/// The key tables' box: `background2`, a blank border with the centred
/// "Key Bindings" title, padding of 1 line and 2 columns
fn draw_table(page: &mut Buffer, theme: &Theme, area: Rect, lines: &[Line<'static>]) {
    page.set_style(area, Style::new().bg(theme.background2));
    if let Some(title) = border_label(TABLE_TITLE, area.width) {
        let label = format!(" {title} ");
        let free = (area.width as usize).saturating_sub(2 + label.chars().count());
        let style = Style::new().fg(theme.background1).bg(theme.primary);
        page.set_string(area.x + 1 + (free / 2) as u16, area.y, label, style);
    }
    let inner = area.width.saturating_sub(6);
    for (i, line) in lines.iter().enumerate() {
        page.set_line(area.x + 3, area.y + 2 + i as u16, line, inner);
    }
}

/// The groups as Python renders them: each group's title (blank for the
/// unnamed group), then a grid of `key -> description` rows and an empty row
pub fn table_lines(theme: &Theme, groups: &[HelpGroup], width: usize) -> Vec<Line<'static>> {
    let title = Style::new().fg(theme.background3).bg(theme.primary);
    let key = Style::new().fg(theme.primary);
    let arrow = Style::new().fg(blend(theme.foreground1, theme.background2, 0.6));
    let description = Style::new()
        .fg(theme.secondary)
        .add_modifier(Modifier::BOLD);

    let mut lines = Vec::new();
    for group in groups {
        if group.name.is_empty() {
            lines.push(Line::default());
        } else {
            let line = Line::styled(format!(" {} ", group.name), title);
            lines.extend(wrap(&line, width, Overflow::Fold));
        }

        let rows: Vec<[Line<'static>; 3]> = group
            .rows
            .iter()
            .map(|row| {
                [
                    Line::styled(row.keys.clone(), key),
                    Line::styled("->", arrow),
                    Line::styled(row.description.clone(), description),
                ]
            })
            .chain(iter::once(Default::default()))
            .collect();
        lines.extend(grid(&rows, width));
    }
    lines
}

/// Right padding of each column: Rich's `Table.grid(padding=(0, 1))`
/// collapses the padding between columns to 1 and leaves the edges bare
const PADDING: [usize; 3] = [1, 1, 0];

/// Lays out rows of three cells like Rich's expanding grid
fn grid(rows: &[[Line<'static>; 3]], width: usize) -> Vec<Line<'static>> {
    let widest: Vec<usize> = (0..3)
        .map(|c| {
            rows.iter()
                .map(|row| row[c].width() + PADDING[c])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let widths = column_widths(&widest, width, true);

    let mut lines = Vec::new();
    for row in rows {
        let cells: Vec<Vec<Line<'static>>> = row
            .iter()
            .zip(&widths)
            .zip(PADDING)
            .map(
                |((cell, &width), padding)| match width.saturating_sub(padding) {
                    0 => vec![Line::default()],
                    inner => wrap(cell, inner, Overflow::Ellipsis),
                },
            )
            .collect();
        let height = cells.iter().map(Vec::len).max().unwrap_or(1);
        for y in 0..height {
            let mut spans = Vec::new();
            for (cell, &width) in cells.iter().zip(&widths) {
                let line = cell.get(y).cloned().unwrap_or_default();
                let pad = width.saturating_sub(line.width());
                spans.extend(line.spans);
                spans.push(Span::raw(" ".repeat(pad)));
            }
            lines.push(Line::from(spans));
        }
    }
    lines
}

/// The thank-you line, the GitHub link and how to go back, wrapped to
/// `width` (by Textual's rules: these are a `Static`'s text, not a table)
fn outro_lines(theme: &Theme, width: usize) -> Vec<Line<'static>> {
    let plain = Style::new().fg(TEXTUAL_FOREGROUND);
    let link = Style::new()
        .fg(theme.primary)
        .bg(theme.background3)
        .add_modifier(Modifier::ITALIC);
    let exit = Style::new().fg(theme.background1).bg(theme.primary);
    let lines = [
        Line::styled(
            "     Thanks for using Dooit <3",
            Style::new().fg(theme.purple),
        ),
        Line::from(vec![
            Span::styled("You can find this project on ", plain),
            Span::styled(" github -> ", link),
        ]),
        Line::default(),
        Line::from(vec![
            Span::styled("     Use ", plain),
            Span::styled(" escape ", exit),
            Span::styled(" to go back", plain),
        ]),
    ];
    lines
        .iter()
        .flat_map(|line| wrap_content(line, width))
        .collect()
}

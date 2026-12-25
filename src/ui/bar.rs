//! The one-line bar at the bottom
//!
//! It shows the `[[bar]]` widgets (`crate::bar`), or an overlay instead of
//! them: a notification, the confirm, search or sort bar. Widgets are laid
//! out as Python's bar did, a Rich grid with a column per widget
//! (`column_widths`).

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Padding, Paragraph};

use super::table::{collapse_widths, ratio_distribute, ratio_distribute_min, ratio_reduce};
use super::wrap::{Overflow, wrap};
use crate::app::{App, BarOverlay, SortBar};
use crate::bar::Width;
use crate::notify::{Level, Notification};
use crate::theme::Theme;

/// One widget of the bar, ready to place
pub struct Segment {
    pub text: Line<'static>,
    pub width: Width,
    /// Covers the whole width before the text is drawn (spacers); other
    /// widgets colour only their text, the rest of a fixed width keeps the
    /// bar's colours, as in Python
    pub fill: Option<Style>,
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    match &app.overlay {
        Some(BarOverlay::Notification(notification)) => {
            draw_notification(frame, area, &app.theme, notification)
        }
        Some(BarOverlay::Confirm(_)) => draw_confirm(frame, area, &app.theme),
        Some(BarOverlay::Search { input, .. }) => {
            let text = Line::from(format!("/{}", input.draw()));
            frame.render_widget(Paragraph::new(text).style(base_style(&app.theme)), area);
        }
        Some(BarOverlay::Sort(bar)) => draw_sort(frame, area, &app.theme, bar),
        None => {
            frame.render_widget(Paragraph::new("").style(base_style(&app.theme)), area);
            draw_segments(frame.buffer_mut(), area, &segments(app));
        }
    }
}

/// Every bar's colours, from Python's `BarBase`
fn base_style(theme: &Theme) -> Style {
    Style::new().bg(theme.background2).fg(theme.foreground3)
}

/// Python's sort bar: each option as ` name `, the selected one on `secondary`
pub fn draw_sort(frame: &mut Frame, area: Rect, theme: &Theme, bar: &SortBar) {
    let selected = Style::new().bg(theme.secondary);
    let spans: Vec<Span> = bar
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let text = format!(" {} ", option.name());
            if index == bar.selected {
                Span::styled(text, selected)
            } else {
                Span::raw(text)
            }
        })
        .collect();
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(base_style(theme)),
        area,
    );
}

/// The message on the level's colour, with a space of padding at each end
pub fn draw_notification(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    notification: &Notification,
) {
    let bg = match notification.level {
        Level::Info => theme.primary,
        Level::Warning => theme.yellow,
        Level::Error => theme.red,
    };
    let block = Block::new()
        .padding(Padding::horizontal(1))
        .style(Style::new().fg(theme.background1).bg(bg));
    frame.render_widget(
        Paragraph::new(notification.message.clone()).block(block),
        area,
    );
}

/// Python's confirm bar: the question in bold `background1` on red, with a
/// space of padding at each end
pub fn draw_confirm(frame: &mut Frame, area: Rect, theme: &Theme) {
    let block = Block::new()
        .padding(Padding::horizontal(1))
        .style(Style::new().bg(theme.red));
    let text = Span::styled(
        CONFIRM_MESSAGE,
        Style::new()
            .fg(theme.background1)
            .add_modifier(Modifier::BOLD),
    );
    frame.render_widget(Paragraph::new(Line::from(text)).block(block), area);
}

pub const CONFIRM_MESSAGE: &str = "Are you sure? [y/N]";

/// The configured widgets (`App::bar`) as they look right now
pub fn segments(app: &App) -> Vec<Segment> {
    let state = app.bar_state();
    app.bar
        .iter()
        .map(|widget| Segment {
            text: widget.render(&state).line(&app.theme),
            width: widget.width,
            fill: widget
                .fills()
                .then(|| widget.full_style(app.mode).resolve(&app.theme)),
        })
        .collect()
}

/// Places the segments left to right like Python's bar, a Rich grid with a
/// column per widget: fitting widgets with no text are left out, and when
/// they don't all fit, the text is cut short with `…`
pub fn draw_segments(buffer: &mut Buffer, area: Rect, segments: &[Segment]) {
    let segments: Vec<&Segment> = segments
        .iter()
        .filter(|s| s.width != Width::Fit || s.text.width() > 0)
        .collect();
    let columns: Vec<Column> = segments
        .iter()
        .map(|s| match s.width {
            Width::Fit => Column::Sized(s.text.width()),
            Width::Fixed(width) => Column::Sized(width.into()),
            Width::Fill => Column::Fill(s.text.width()),
        })
        .collect();

    let mut x = area.x;
    for (segment, width) in segments
        .iter()
        .zip(column_widths(&columns, area.width.into()))
    {
        let width = (width as u16).min(area.right().saturating_sub(x));
        if width == 0 {
            continue;
        }
        let cell = Rect::new(x, area.y, width, 1);
        if let Some(fill) = segment.fill {
            buffer.set_style(cell, fill);
        }
        if let Some(line) = wrap(&segment.text, width.into(), Overflow::Ellipsis).first() {
            buffer.set_line(x, area.y, line, width);
        }
        x += width;
    }
}

/// A bar column: a width of its own (fitting or fixed), or a share of the
/// free space, given how wide its text is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Sized(usize),
    Fill(usize),
}

/// Each column's width, as Rich's `Table._calculate_column_widths` works it
/// out for Python's bar: a grid that expands when it has a filling column,
/// fills sharing the free space evenly (earlier ones get the odd column);
/// when too wide, fills shrink first, then every column evenly
pub fn column_widths(columns: &[Column], max_width: usize) -> Vec<usize> {
    let flexible: Vec<bool> = columns
        .iter()
        .map(|c| matches!(c, Column::Fill(_)))
        .collect();
    let measure = |column: &Column, max: usize| match *column {
        Column::Sized(width) => width.min(max),
        Column::Fill(text) => text.min(max),
    };
    let mut widths: Vec<usize> = columns
        .iter()
        .map(|c| measure(c, max_width).max(1))
        .collect();
    let expand = flexible.contains(&true);

    if expand {
        let fixed: usize = columns
            .iter()
            .zip(&flexible)
            .filter(|(_, flex)| !**flex)
            .map(|(c, _)| measure(c, max_width))
            .sum();
        let fills = flexible.iter().filter(|f| **f).count();
        let shares = ratio_distribute_min(
            max_width as i64 - fixed as i64,
            &vec![1; fills],
            &vec![1; fills],
        );
        let mut shares = shares.into_iter();
        for (width, flex) in widths.iter_mut().zip(&flexible) {
            if *flex {
                *width = shares.next().unwrap_or(1);
            }
        }
    }

    let mut table_width: usize = widths.iter().sum();
    if table_width > max_width {
        widths = collapse_widths(&widths, &flexible, max_width);
        table_width = widths.iter().sum();
        if table_width > max_width {
            let excess = table_width - max_width;
            widths = ratio_reduce(excess, &vec![1; widths.len()], &widths.clone(), &widths);
        }
        widths = columns
            .iter()
            .zip(&widths)
            .map(|(c, &width)| measure(c, width))
            .collect();
        table_width = widths.iter().sum();
    }
    if table_width < max_width && expand {
        let extra = ratio_distribute(max_width - table_width, &widths);
        for (width, extra) in widths.iter_mut().zip(extra) {
            *width += extra;
        }
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;
    use Column::{Fill, Sized};

    #[test]
    fn without_a_fill_the_widgets_keep_their_widths() {
        assert_eq!(column_widths(&[Sized(8), Sized(10)], 80), [8, 10]);
    }

    #[test]
    fn fills_share_the_free_space() {
        // the default bar at 80 columns
        let columns = [Sized(8), Fill(1), Sized(10), Sized(1), Sized(8)];
        assert_eq!(column_widths(&columns, 80), [8, 53, 10, 1, 8]);
        // earlier fills take the odd column, as in Rich
        assert_eq!(column_widths(&[Fill(1), Sized(3), Fill(1)], 10), [4, 3, 3]);
    }

    #[test]
    fn too_wide_shrinks_fills_then_everything() {
        assert_eq!(column_widths(&[Sized(6), Fill(1), Sized(6)], 12), [6, 0, 6]);
        assert_eq!(column_widths(&[Sized(6), Sized(6)], 10), [5, 5]);
    }
}

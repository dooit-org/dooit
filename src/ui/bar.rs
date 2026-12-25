//! The one-line bar at the bottom

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Padding, Paragraph};

use crate::app::{App, BarOverlay, Mode, SortBar};
use crate::notify::{Level, Notification};
use crate::theme::Theme;

/// One piece of the bar
pub struct Segment {
    pub text: Line<'static>,
    pub style: Style,
    pub width: SegmentWidth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentWidth {
    /// As wide as its text; left out when the text is empty
    Fit,
    Fixed(u16),
    /// Takes the space left over
    Fill,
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
            draw_segments(frame, area, &default_segments(app));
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

/// The built-in bar: mode, a gap, the clock, a space, the user name
pub fn default_segments(app: &App) -> Vec<Segment> {
    let theme = &app.theme;
    let filled = Style::new().fg(theme.background1).bg(theme.secondary);
    let mode_bg = match app.mode {
        Mode::Insert => theme.secondary,
        _ => theme.primary,
    };

    vec![
        Segment {
            text: Line::from(format!(" {} ", app.mode.name())),
            style: Style::new().fg(theme.background1).bg(mode_bg),
            width: SegmentWidth::Fit,
        },
        Segment {
            text: Line::default(),
            style: Style::new(),
            width: SegmentWidth::Fill,
        },
        Segment {
            text: Line::from(format!(" {} ", app.now().format("%H:%M:%S"))),
            style: filled,
            width: SegmentWidth::Fit,
        },
        Segment {
            text: Line::default(),
            style: Style::new(),
            width: SegmentWidth::Fixed(1),
        },
        Segment {
            text: Line::from(format!(" {} ", app.username)),
            style: filled,
            width: SegmentWidth::Fit,
        },
    ]
}

pub fn draw_segments(frame: &mut Frame, area: Rect, segments: &[Segment]) {
    let segments: Vec<&Segment> = segments
        .iter()
        .filter(|s| s.width != SegmentWidth::Fit || s.text.width() > 0)
        .collect();

    let constraints: Vec<Constraint> = segments
        .iter()
        .map(|s| match s.width {
            SegmentWidth::Fit => Constraint::Length(s.text.width() as u16),
            SegmentWidth::Fixed(w) => Constraint::Length(w),
            SegmentWidth::Fill => Constraint::Fill(1),
        })
        .collect();

    let areas = Layout::horizontal(constraints).split(area);
    for (segment, area) in segments.iter().zip(areas.iter()) {
        frame.render_widget(
            Paragraph::new(segment.text.clone()).style(segment.style),
            *area,
        );
    }
}

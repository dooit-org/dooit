//! The one-line bar at the bottom
//!
//! It shows the `[[bar]]` widgets (`crate::bar`), or an overlay instead of
//! them: a notification, the confirm, search or sort bar.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Padding, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, BarOverlay, SortBar};
use crate::bar::{BarWidget, WidgetKind, Width};
use crate::input::Input;
use crate::notify::{Level, Notification};
use crate::store::{Id, Store};
use crate::theme::Theme;
use crate::tree::Node;
use crate::ui::ellipsis;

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
        Some(BarOverlay::Confirm(node)) => {
            let text = confirm_text(&app.store, *node, area.width.saturating_sub(2).into());
            draw_confirm(frame, area, &app.theme, text);
        }
        Some(BarOverlay::Search { input, tree }) => draw_search(frame, area, app, input, *tree),
        Some(BarOverlay::Sort(bar)) => draw_sort(frame, area, &app.theme, bar),
        None => {
            frame.render_widget(Paragraph::new("").style(base_style(&app.theme)), area);
            draw_segments(frame.buffer_mut(), area, &segments(app));
        }
    }
}

/// The search bar: the mode widget's SEARCH label, the query with the
/// terminal cursor in it, and how many items match on the right
fn draw_search(frame: &mut Frame, area: Rect, app: &App, input: &Input, tree: Option<Id>) {
    let fallback = BarWidget::new(WidgetKind::Mode { modes: [].into() });
    let is_mode = |w: &&BarWidget| matches!(w.kind, WidgetKind::Mode { .. });
    let mode = app.bar.iter().find(is_mode).unwrap_or(&fallback);
    let mut line = mode.render(&app.bar_state()).line(&app.theme);
    let before: String = input.value().chars().take(input.cursor()).collect();
    let x = area.x + line.width() as u16 + 1 + before.width() as u16;
    line.push_span(format!(" {}", input.value()));
    frame.render_widget(Paragraph::new(line).style(base_style(&app.theme)), area);
    frame.set_cursor_position((x.min(area.right().saturating_sub(1)), area.y));

    if !input.is_empty() {
        let count = app.tree_rows(tree).iter().filter(|r| !r.dimmed).count();
        let count = match count {
            0 => "no matches ".to_string(),
            1 => "1 match ".to_string(),
            n => format!("{n} matches "),
        };
        frame.render_widget(Paragraph::new(count).right_aligned(), area);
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
pub fn draw_confirm(frame: &mut Frame, area: Rect, theme: &Theme, text: String) {
    let block = Block::new()
        .padding(Padding::horizontal(1))
        .style(Style::new().bg(theme.red));
    let text = Span::styled(
        text,
        Style::new()
            .fg(theme.background1)
            .add_modifier(Modifier::BOLD),
    );
    frame.render_widget(Paragraph::new(Line::from(text)).block(block), area);
}

/// `Remove "Plan trip" and its 3 todos? [y/N]`, counting everything inside
/// and cutting the description short to fit `width`
fn confirm_text(store: &Store, node: Node, width: usize) -> String {
    let inside = store.subtree(node);
    // the item itself isn't inside
    let is_workspace = matches!(node, Node::Workspace(_));
    let workspaces = inside.workspaces.len().saturating_sub(is_workspace.into());
    let todos = inside.todos.len().saturating_sub((!is_workspace).into());
    let parts: Vec<String> = [(workspaces, "workspace"), (todos, "todo")]
        .into_iter()
        .filter(|&(n, _)| n > 0)
        .map(|(n, what)| format!("{n} {what}{}", if n == 1 { "" } else { "s" }))
        .collect();
    let rest = match parts.is_empty() {
        true => "? [y/N]".to_string(),
        false => format!(" and its {}? [y/N]", parts.join(" and ")),
    };
    let room = width.saturating_sub(rest.width() + r#"Remove """#.len());
    format!(
        r#"Remove "{}"{rest}"#,
        ellipsis(store.description(node), room)
    )
}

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

/// Places the segments left to right, like Python's bar: fitting widgets
/// with no text are left out and fills share the free space. When they
/// don't all fit, the one at the edge is cut short and the rest are left
/// out, as Textual clips a row.
pub fn draw_segments(buffer: &mut Buffer, area: Rect, segments: &[Segment]) {
    let width = |s: &Segment| match s.width {
        Width::Fit => s.text.width() as u16,
        Width::Fixed(width) => width,
        Width::Fill => 0,
    };
    let mut fills = segments.iter().filter(|s| s.width == Width::Fill).count() as u16;
    let mut free = area.width.saturating_sub(segments.iter().map(width).sum());
    let mut x = area.x;
    for segment in segments {
        let mut width = width(segment);
        if segment.width == Width::Fill {
            width = free / fills;
            (free, fills) = (free - width, fills - 1);
        }
        let cell = Rect {
            x,
            width: width.min(area.right() - x),
            ..area
        };
        if let Some(fill) = segment.fill {
            buffer.set_style(cell, fill);
        }
        buffer.set_line(cell.x, cell.y, &segment.text, cell.width);
        x += cell.width;
    }
}

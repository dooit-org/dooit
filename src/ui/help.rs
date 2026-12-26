//! The help screen (`?`)
//!
//! Like Python's `HelpScreen`: a "Welcome to Dooit!" header in a tall
//! border, the key tables on `background2` under a "Key Bindings" title, and
//! the outro, each 80% of the width and centred, a line apart. The keys are
//! in sections (`HelpGroup`), in two columns from `TWO_COLUMNS` wide. The page is
//! drawn onto a canvas as tall as it needs and the screen shows a window of
//! it; when it doesn't fit, how far down you are shows in the bottom-right
//! corner (`40%`). The bar doesn't show beneath it.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Padding, Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, HelpGroup};
use crate::theme::{Theme, blend};
use crate::ui::pane::draw_counter;
use crate::ui::wrap::{hanging, wrap};

pub const HEADER: &str = "Welcome to Dooit!";

/// From this screen width the sections go in two columns
const TWO_COLUMNS: u16 = 120;

/// Between the two columns
const GAP: usize = 4;

/// Draws the help screen over the whole `area`, and records how far it can
/// scroll
pub fn draw(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(mut help) = app.help else {
        return;
    };
    let theme = &app.theme;
    let page = render_page(theme, &app.help_groups(), area.width);
    help.max_scroll = page.area.height.saturating_sub(area.height).into();
    help.scroll = help.scroll.min(help.max_scroll);
    app.help = Some(help);

    let buffer = frame.buffer_mut();
    buffer.set_style(area, Style::new().bg(theme.background1));
    for position in area.positions() {
        let from = (
            position.x - area.x,
            position.y - area.y + help.scroll as u16,
        );
        if page.area.contains(from.into()) {
            buffer[position] = page[from].clone();
        }
    }
    if let Some(percent) = (help.scroll * 100).checked_div(help.max_scroll) {
        let style = Style::new().fg(theme.background1).bg(theme.primary);
        draw_counter(buffer, area, &format!("{percent}%"), style);
    }
}

/// The whole help page, `width` wide and as tall as it needs
fn render_page(theme: &Theme, groups: &[HelpGroup], width: u16) -> Buffer {
    let column = Layout::horizontal([Constraint::Percentage(80)]).flex(Flex::Center);
    let [area] = column.areas(Rect::new(0, 0, width, 0));
    let header = wrap(&Line::from(HEADER), area.width.saturating_sub(2).into());
    let keys = key_lines(theme, groups, area.width.saturating_sub(6).into(), width);
    let outro: Vec<Line> = outro_lines(theme)
        .iter()
        .flat_map(|line| wrap(line, area.width.into()))
        .collect();

    let heights = [1, header.len() + 2, 1, keys.len() + 4, 1, outro.len(), 1];
    let height = heights.iter().sum::<usize>() as u16;
    let mut page = Buffer::empty(Rect::new(0, 0, width, height));
    page.set_style(
        page.area,
        Style::new().bg(theme.background1).fg(theme.foreground3),
    );
    let [area] = column.areas(page.area);
    let [_, header_area, _, keys_area, _, outro_area, _] =
        Layout::vertical(heights.map(|h| Constraint::Length(h as u16))).areas(area);

    Paragraph::new(header)
        .centered()
        .block(
            Block::bordered()
                .border_set(border::ONE_EIGHTH_TALL)
                .border_style(theme.background3),
        )
        .render(header_area, &mut page);
    let title = Line::styled(
        " Key Bindings ",
        Style::new().fg(theme.background1).bg(theme.primary),
    );
    Paragraph::new(keys)
        .block(
            Block::new()
                .title(title.centered())
                .padding(Padding::new(3, 3, 1, 2)),
        )
        .bg(theme.background2)
        .render(keys_area, &mut page);
    Paragraph::new(outro)
        .centered()
        .render(outro_area, &mut page);
    page
}

/// The sections `width` wide, in two columns on a screen `screen` wide or
/// wider: the first sections on the left until about half the lines are.
/// The arrows line up in each column.
fn key_lines(theme: &Theme, groups: &[HelpGroup], width: usize, screen: u16) -> Vec<Line<'static>> {
    let table = |groups: &[HelpGroup], width| {
        let rows = groups.iter().flat_map(|g| &g.rows);
        let widest = rows.map(|r| r.keys.width()).max().unwrap_or(0);
        table_lines(theme, groups, width, widest)
    };
    if screen < TWO_COLUMNS {
        return table(groups, width);
    }
    let half = width.saturating_sub(GAP) / 2;
    let heights: Vec<usize> = (groups.chunks(1)).map(|g| table(g, half).len()).collect();
    let total: usize = heights.iter().sum();
    let (mut split, mut above) = (0, 0);
    while split < heights.len() && 2 * above + heights[split] <= total {
        (above, split) = (above + heights[split], split + 1);
    }
    let (left, right) = (table(&groups[..split], half), table(&groups[split..], half));
    (0..left.len().max(right.len()))
        .map(|i| {
            let mut line = left.get(i).cloned().unwrap_or_default();
            line.push_span(" ".repeat((half + GAP).saturating_sub(line.width())));
            line.spans
                .extend(right.get(i).cloned().unwrap_or_default().spans);
            line
        })
        .collect()
}

/// Each group's title (blank for the unnamed group), its `key -> description`
/// rows (keys padded to `widest`), descriptions wrapping under themselves,
/// and an empty line
fn table_lines(
    theme: &Theme,
    groups: &[HelpGroup],
    width: usize,
    widest: usize,
) -> Vec<Line<'static>> {
    let title = Style::new().fg(theme.background3).bg(theme.primary);
    let arrow = Style::new().fg(blend(theme.foreground1, theme.background2, 0.6));
    let description = Style::new().fg(theme.secondary).bold();
    let mut lines = Vec::new();
    for group in groups {
        lines.push(match group.name.as_str() {
            "" => Line::default(),
            // on the span, so it stays the title's width beside another column
            name => Line::from(Span::styled(format!(" {name} "), title)),
        });
        for row in &group.rows {
            let pad = " ".repeat(widest - row.keys.width());
            let lead = Line::from(vec![
                Span::styled(format!("{}{pad} ", row.keys), theme.primary),
                Span::styled("-> ", arrow),
            ]);
            let text = Line::styled(row.description.clone(), description);
            lines.extend(hanging(lead, &text, width));
        }
        lines.push(Line::default());
    }
    lines
}

/// The thank-you line, the GitHub link and how to go back
fn outro_lines(theme: &Theme) -> [Line<'static>; 4] {
    let link = Style::new()
        .fg(theme.primary)
        .bg(theme.background3)
        .italic();
    let exit = Style::new().fg(theme.background1).bg(theme.primary);
    [
        Line::styled("Thanks for using Dooit <3", theme.purple),
        Line::from(vec![
            Span::raw("You can find this project on "),
            Span::styled(" github -> ", link),
        ]),
        Line::default(),
        Line::from(vec![
            Span::raw("Use "),
            Span::styled(" escape ", exit),
            Span::raw(" to go back"),
        ]),
    ]
}

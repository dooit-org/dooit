//! Helpers shared by the integration tests

#![allow(dead_code)]

use chrono::NaiveDateTime;
use dooit::app::App;
use dooit::store::Store;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;

/// An app on an in-memory database with a fixed clock and user name
pub fn app(store: Store) -> App {
    let mut app = App::new(store);
    app.fixed_now = Some(now());
    app.username = "tester".into();
    app
}

pub fn now() -> NaiveDateTime {
    NaiveDateTime::parse_from_str("2026-12-25 10:30:00", "%Y-%m-%d %H:%M:%S").unwrap()
}

pub fn press(app: &mut App, keys: &[&str]) {
    for key in keys {
        app.handle_key(key);
    }
}

/// Renders the app into a buffer of the given size
pub fn render(app: &mut App, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| dooit::ui::draw(frame, app)).unwrap();
    terminal.backend().buffer().clone()
}

/// Renders the app, with where the terminal cursor shows (`None` when hidden)
pub fn render_cursor(app: &mut App, width: u16, height: u16) -> (Buffer, Option<(u16, u16)>) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| dooit::ui::draw(frame, app)).unwrap();
    let backend = terminal.backend();
    let cursor = backend
        .cursor_visible()
        .then(|| backend.cursor_position().into());
    (backend.buffer().clone(), cursor)
}

/// The buffer's text, one string per line, trailing spaces kept
pub fn text(buffer: &Buffer) -> String {
    let area = buffer.area;
    (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The screen with its styles, compactly: the text, each distinct style with
/// a letter (colours, bold, italic, underline, strike), then the screen drawn
/// with those letters
pub fn style_dump(buffer: &Buffer) -> String {
    use ratatui::style::{Color, Modifier};
    use std::collections::HashMap;

    let hex = |color: Color| match color {
        Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        other => format!("{other:?}"),
    };
    let names = [
        (Modifier::BOLD, " bold"),
        (Modifier::ITALIC, " italic"),
        (Modifier::UNDERLINED, " underline"),
        (Modifier::CROSSED_OUT, " strike"),
        (Modifier::DIM, " dim"),
        (Modifier::REVERSED, " reverse"),
    ];
    let mut letters: HashMap<String, char> = HashMap::new();
    let mut legend = Vec::new();
    let mut grid = String::new();
    let area = buffer.area;
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = &buffer[(x, y)];
            let mut key = format!("{} on {}", hex(cell.fg), hex(cell.bg));
            for (modifier, name) in names {
                if cell.modifier.contains(modifier) {
                    key.push_str(name);
                }
            }
            let next = (b'a' + letters.len() as u8) as char;
            let letter = *letters.entry(key.clone()).or_insert_with(|| {
                legend.push(format!("{next} {key}"));
                next
            });
            grid.push(letter);
        }
        grid.push('\n');
    }
    format!("{}\n\n{}\n\n{grid}", text(buffer), legend.join("\n"))
}

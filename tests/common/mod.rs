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

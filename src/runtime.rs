//! The terminal event loop

use std::io;
use std::time::Duration;

use chrono::{Local, Timelike};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use crate::app::App;
use crate::keys::key_name;
use crate::ui;

/// Runs dooit in the terminal until the user quits
pub fn run(app: &mut App) -> io::Result<()> {
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, app);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    loop {
        terminal.draw(|frame| ui::draw(frame, app))?;
        if app.should_quit {
            return Ok(());
        }

        if event::poll(wait_time())? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    app.handle_key(&key_name(&key));
                }
                _ => {}
            }
        }
        app.tick();
    }
}

/// Wakes up at least at the next second, so the clock stays current
fn wait_time() -> Duration {
    let millis = 1000 - Local::now().nanosecond() / 1_000_000 % 1000;
    Duration::from_millis(u64::from(millis).min(250))
}

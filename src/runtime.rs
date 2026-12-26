//! The terminal event loop

use std::io;
use std::time::{Duration, Instant};

use chrono::{Local, Timelike};
use crossterm::clipboard::CopyToClipboard;
use ratatui::DefaultTerminal;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind,
};
use ratatui::crossterm::execute;

use crate::app::App;
use crate::keys::key_name;
use crate::ui;

/// Runs dooit in the terminal until the user quits
pub fn run(app: &mut App) -> io::Result<()> {
    let mut terminal = ratatui::init();
    // Pasted text arrives in one piece, for the editor; the cursor (shown
    // only while editing or searching) is a thin bar, like a text field's
    let _ = execute!(
        io::stdout(),
        EnableBracketedPaste,
        SetCursorStyle::SteadyBar
    );
    let result = event_loop(&mut terminal, app);
    app.shutdown();
    // commands never outlive dooit
    app.stop_commands();
    let _ = execute!(
        io::stdout(),
        DisableBracketedPaste,
        SetCursorStyle::DefaultUserShape
    );
    ratatui::restore();
    result
}

/// How often to look for changes another program made to the database
const RELOAD_CHECK: Duration = Duration::from_secs(1);

fn event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    let mut last_check = Instant::now();
    loop {
        terminal.draw(|frame| ui::draw(frame, app))?;
        if app.should_quit {
            return Ok(());
        }

        // a running ticker turns over between the clock's seconds
        let wait = app.next_wake().map_or(wait_time(), |d| d.min(wait_time()));
        if event::poll(wait)? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    app.handle_key(&key_name(&key));
                }
                Event::Paste(text) => app.handle_paste(&text),
                _ => {}
            }
        }
        // the system clipboard, through the terminal's OSC 52 sequence: works
        // over SSH and without a clipboard tool, like Textual's
        if let Some(text) = app.take_clipboard_text() {
            execute!(
                terminal.backend_mut(),
                CopyToClipboard::to_clipboard_from(text)
            )?;
        }
        app.tick();
        if last_check.elapsed() >= RELOAD_CHECK {
            last_check = Instant::now();
            app.reload_if_changed();
        }
    }
}

/// Wakes up at least at the next second, so the clock stays current
fn wait_time() -> Duration {
    let millis = 1000 - Local::now().nanosecond() / 1_000_000 % 1000;
    Duration::from_millis(u64::from(millis).min(250))
}

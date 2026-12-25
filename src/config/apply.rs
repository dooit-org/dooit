//! Puts a loaded config into the app
//!
//! Each section has its own step, so later tickets add theirs (column
//! formatting, bar, dashboard) beside these. Problems found while applying
//! (an unknown action) go into the same `Problems` as the file's own.

use super::{Config, Problems, bar, keys};
use crate::app::App;
use crate::bar::default_bar;
use crate::keys::KeyMap;

/// Applies every section dooit supports so far
pub fn apply(app: &mut App, config: &Config, problems: &mut Problems) {
    apply_themes(app, config);
    app.settings = config.settings();
    app.todo_layout = config.todo_layout();
    app.formats = config.formats();
    app.dashboard = config.dashboard();
    app.appearance = config.appearance();
    apply_keys(app, config, problems);
    apply_bar(app, config, problems);
}

/// `[[bar]]`: the widgets in order, or the default bar when there are none
/// (none written, or every entry rejected). After the keys: tickers bind
/// theirs only where `[keys]` left room.
pub fn apply_bar(app: &mut App, config: &Config, problems: &mut Problems) {
    let (widgets, ticker_keys) = bar::build(&config.bar_entries(), problems);
    app.bar = if widgets.is_empty() {
        default_bar()
    } else {
        widgets
    };
    bar::bind_ticker_keys(&mut app.keys, &ticker_keys, problems);
}

/// `theme` and `[themes]`: every theme becomes available to `set_theme`,
/// and the chosen one is shown. Before the keys, which check `set_theme`'s
/// argument against these.
pub fn apply_themes(app: &mut App, config: &Config) {
    app.themes = config.themes();
    let chosen = app.themes.iter().find(|t| t.name == config.theme());
    // `theme` is checked at load, so it's always found
    app.theme = chosen.cloned().unwrap_or_default();
}

/// `[keys]`: the defaults bound first, then the user's entries, each
/// replacing its key's binding in place (or leaving it, if rejected)
pub fn apply_keys(app: &mut App, config: &Config, problems: &mut Problems) {
    let mut keymap = KeyMap::new();
    let themes: Vec<&str> = app.themes.iter().map(|t| t.name.as_str()).collect();
    keys::bind(&mut keymap, &config.keys, &themes, problems);
    app.keys = keymap;
}

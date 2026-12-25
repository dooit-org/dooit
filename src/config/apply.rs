//! Puts a loaded config into the app
//!
//! Each section has its own step, so later tickets add theirs (theme, column
//! formatting, bar, dashboard) beside these. Problems found while applying
//! (an unknown action) go into the same `Problems` as the file's own.

use super::{Config, Problems, keys};
use crate::app::App;
use crate::keys::KeyMap;

/// Applies every section dooit supports so far
pub fn apply(app: &mut App, config: &Config, problems: &mut Problems) {
    app.settings = config.settings();
    app.todo_layout = config.todo_layout();
    apply_keys(app, config, problems);
}

/// `[keys]`: the defaults bound first, then the user's entries, each
/// replacing its key's binding in place (or leaving it, if rejected)
pub fn apply_keys(app: &mut App, config: &Config, problems: &mut Problems) {
    let mut keymap = KeyMap::new();
    keys::bind(&mut keymap, &config.keys, problems);
    app.keys = keymap;
}

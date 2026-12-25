//! Puts a loaded config into the app
//!
//! Each section has its own step, so later tickets add theirs (column
//! formatting, bar, dashboard) beside these. Problems found while applying
//! (an unknown action) go into the same `Problems` as the file's own.
//!
//! The order with a `config.lua`: the TOML settings (`apply_settings`), then
//! the Lua, then what may name things the Lua defines (`apply_bindings`:
//! `[keys]` can bind Lua actions, `[[bar]]` can use Lua widget types).

use super::{Config, Problems, bar, keys};
use crate::app::App;
use crate::keys::KeyMap;
use crate::lua::{self, LuaSource};

/// Applies every section, with no `config.lua`
pub fn apply(app: &mut App, config: &Config, problems: &mut Problems) {
    apply_settings(app, config);
    apply_bindings(app, config, problems);
}

/// Applies the TOML, runs `config.lua` (if given), then binds keys and
/// builds the bar; returns the Lua problems (`config.toml`'s go in
/// `problems`)
pub fn apply_with_lua(
    app: &mut App,
    config: &Config,
    problems: &mut Problems,
    source: Option<&LuaSource>,
) -> Vec<String> {
    apply_settings(app, config);
    let lua_problems = source.map(|s| lua::load(app, s)).unwrap_or_default();
    apply_bindings(app, config, problems);
    lua_problems
}

/// The sections that name nothing Lua defines
pub fn apply_settings(app: &mut App, config: &Config) {
    apply_themes(app, config);
    app.settings = config.general.clone();
    app.todo_layout = config.todo_layout();
    app.formats = config.formats();
    app.dashboard = config.dashboard.clone();
    app.appearance = config.appearance;
}

/// `[keys]` and `[[bar]]`, after `config.lua` has run
pub fn apply_bindings(app: &mut App, config: &Config, problems: &mut Problems) {
    apply_keys(app, config, problems);
    apply_bar(app, config, problems);
}

/// `[[bar]]`: the widgets in order, or the default bar when there are none
/// (none written, or every entry rejected). After the keys: tickers bind
/// theirs only where `[keys]` left room.
pub fn apply_bar(app: &mut App, config: &Config, problems: &mut Problems) {
    let lua_widgets: Vec<_> = app.lua.as_ref().map_or_else(Vec::new, |lua| {
        let hooks = crate::lua::hooks(lua);
        hooks
            .widgets
            .iter()
            .map(|(widget, _)| widget.clone())
            .collect()
    });
    let (mut widgets, mut ticker_keys) = bar::build(&config.bar, &lua_widgets, problems);
    if widgets.is_empty() {
        (widgets, ticker_keys) = bar::build(&super::defaults().bar, &[], problems);
    }
    app.bar = widgets;
    bar::bind_ticker_keys(&mut app.keys, &ticker_keys, problems);
}

/// `theme` and `[themes]`: every theme becomes available to `set_theme`,
/// and the chosen one is shown
pub fn apply_themes(app: &mut App, config: &Config) {
    app.themes = super::themes::build(&config.themes);
    let chosen = app.themes.iter().find(|t| t.name == config.theme);
    // `theme` is checked at load, so it's always found
    app.theme = chosen.cloned().unwrap_or_default();
}

/// `[keys]`: the defaults bound first, then the user's entries, each
/// replacing its key's binding in place (or leaving it, if rejected)
pub fn apply_keys(app: &mut App, config: &Config, problems: &mut Problems) {
    let mut keymap = KeyMap::new();
    let lua_actions = app.lua_actions();
    let lua_actions: Vec<&str> = lua_actions.iter().map(String::as_str).collect();
    let entries = config.keys.iter().chain(&config.user_keys);
    keys::bind(&mut keymap, entries, &lua_actions, problems);
    app.keys = keymap;
}

//! `theme` and `[themes.<name>]`: checking the names and building the themes
//!
//! A user theme starts from the theme it `extends` (dooit-nord if it doesn't
//! say) and replaces only the colours it lists. A colour may name another
//! colour; the name means that colour *in the theme being built*, so
//! `secondary = "orange"` beside `orange = "#FE8019"` is the new orange (the
//! Python version looked names up in the parent).
//!
//! `check` runs when the file loads and removes anything that can't be built
//! (an `extends` naming no theme, themes extending each other in a loop,
//! colours naming each other in a loop), reporting each. `build` then can't
//! fail; it still guards against loops so it's safe on unchecked tables.

use toml::{Table, Value};

use super::problems::Problems;
use crate::theme::{BUILTIN_THEMES, Theme};

/// Checks `theme` and every user theme in a merged config table, removing
/// what can't be used so the defaults apply there
pub fn check(table: &mut Table, problems: &mut Problems) {
    let user_themes: Vec<String> = section(table).keys().cloned().collect();
    let mut all: Vec<&str> = BUILTIN_THEMES.to_vec();
    all.extend(user_themes.iter().map(String::as_str));
    all.sort();

    for name in &user_themes {
        let Some(base) = extends(table, name) else {
            continue;
        };
        if base == *name || !all.contains(&base.as_str()) {
            let others: Vec<&str> = all.iter().copied().filter(|t| t != name).collect();
            problems.unknown(&path(&[name, "extends"]), &base, others);
            remove(table, name, "extends");
        }
    }

    for name in &user_themes {
        if let Some((at, chain)) = extends_loop(table, name) {
            let message = format!(
                "themes extend each other in a loop ({}), so '{at}' extends {} instead",
                chain.join(" → "),
                BUILTIN_THEMES[0]
            );
            problems.add(&path(&[&at, "extends"]), message);
            remove(table, &at, "extends");
        }
    }

    for name in &user_themes {
        let keys: Vec<String> = colors(table, name).keys().cloned().collect();
        for key in keys {
            if let Some((at, chain)) = color_loop(colors(table, name), &key) {
                let message = if chain.len() == 2 {
                    format!("'{at}' refers to itself")
                } else {
                    format!(
                        "colors refer to each other in a loop ({})",
                        chain.join(" → ")
                    )
                };
                problems.add(&path(&[name, &at]), message);
                remove(table, name, &at);
            }
        }
    }

    let theme = table
        .get("theme")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !all.contains(&theme.as_str()) {
        problems.unknown(&["theme".to_string()], &theme, all);
        table.insert("theme".into(), Value::String(BUILTIN_THEMES[0].into()));
    }
}

/// Every theme there is: the built-ins, then the user's in file order
pub fn build(themes: &Table) -> Vec<Theme> {
    let mut built = Theme::builtins();
    for name in themes.keys() {
        build_one(name, themes, &mut built, &mut Vec::new());
    }
    built
}

/// Builds `name` (and what it extends) into `built`, returning it
fn build_one(name: &str, themes: &Table, built: &mut Vec<Theme>, seen: &mut Vec<String>) -> Theme {
    if let Some(theme) = built.iter().find(|t| t.name == name) {
        return theme.clone();
    }
    let options = themes.get(name).and_then(Value::as_table);
    let parent = options
        .and_then(|o| o.get("extends"))
        .and_then(Value::as_str)
        .filter(|p| !seen.iter().any(|s| s == p) && *p != name)
        .unwrap_or(BUILTIN_THEMES[0]);
    seen.push(name.to_string());
    let base = build_one(parent, themes, built, seen);

    let mut theme = base.clone();
    theme.name = name.to_string();
    if let Some(options) = options {
        for key in options.keys() {
            if let Some(color) = resolve(options, &base, key, &mut Vec::new()) {
                theme.set(key, color);
            }
        }
    }
    built.push(theme.clone());
    theme
}

/// The colour `key` gets in a theme with these `options` over `base`
fn resolve(
    options: &Table,
    base: &Theme,
    key: &str,
    seen: &mut Vec<String>,
) -> Option<ratatui::style::Color> {
    let value = options.get(key).and_then(Value::as_str)?;
    if let Some(color) = crate::theme::parse_hex(value) {
        return Some(color);
    }
    seen.push(key.to_string());
    let defined_here = options.contains_key(value) && !seen.iter().any(|s| s == value);
    if defined_here {
        resolve(options, base, value, seen)
    } else {
        base.get(value)
    }
}

/// If following `extends` from `name` comes back round, the theme whose
/// `extends` closes the loop and the loop itself (`a → b → a`)
fn extends_loop(table: &Table, name: &str) -> Option<(String, Vec<String>)> {
    let mut chain = vec![name.to_string()];
    let mut current = name.to_string();
    while let Some(parent) = extends(table, &current) {
        if let Some(start) = chain.iter().position(|c| *c == parent) {
            let mut cycle = chain[start..].to_vec();
            cycle.push(parent);
            return Some((current, cycle));
        }
        chain.push(parent.clone());
        current = parent;
    }
    None
}

/// If following colour names from `key` within one theme comes back round,
/// the colour that closes the loop and the loop itself
fn color_loop(colors: &Table, key: &str) -> Option<(String, Vec<String>)> {
    let mut chain = vec![key.to_string()];
    let mut current = key.to_string();
    loop {
        let value = colors.get(&current).and_then(Value::as_str)?;
        if value == "extends" || !colors.contains_key(value) {
            return None;
        }
        if let Some(start) = chain.iter().position(|c| c == value) {
            let mut cycle = chain[start..].to_vec();
            cycle.push(value.to_string());
            return Some((current, cycle));
        }
        chain.push(value.to_string());
        current = value.to_string();
    }
}

fn section(table: &Table) -> &Table {
    super::section(table, "themes")
}

static EMPTY: std::sync::LazyLock<Table> = std::sync::LazyLock::new(Table::new);

/// A user theme's settings
fn colors<'a>(table: &'a Table, name: &str) -> &'a Table {
    section(table)
        .get(name)
        .and_then(Value::as_table)
        .unwrap_or(&EMPTY)
}

fn extends(table: &Table, name: &str) -> Option<String> {
    colors(table, name)
        .get("extends")
        .and_then(Value::as_str)
        .map(String::from)
}

fn remove(table: &mut Table, name: &str, key: &str) {
    if let Some(Value::Table(theme)) = table.get_mut("themes").and_then(|t| t.get_mut(name)) {
        theme.remove(key);
    }
}

fn path(parts: &[&str]) -> Vec<String> {
    std::iter::once("themes")
        .chain(parts.iter().copied())
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load_str;
    use ratatui::style::Color;

    fn themes(text: &str) -> (Vec<Theme>, Vec<String>) {
        let (config, problems) = load_str(text, None);
        (config.themes(), problems.messages)
    }

    fn named<'a>(themes: &'a [Theme], name: &str) -> &'a Theme {
        themes.iter().find(|t| t.name == name).unwrap()
    }

    #[test]
    fn a_theme_changes_only_what_it_lists() {
        let (themes, problems) = themes(
            "[themes.mine]\nextends = \"dooit-gruvbox\"\nprimary = \"#FE8019\"\nred = \"#f00\"\n",
        );
        assert!(problems.is_empty(), "{problems:?}");
        let gruvbox = Theme::builtin("dooit-gruvbox").unwrap();
        let mine = named(&themes, "mine");
        assert_eq!(mine.primary, Color::Rgb(0xFE, 0x80, 0x19));
        assert_eq!(mine.red, Color::Rgb(255, 0, 0));
        assert_eq!(mine.background1, gruvbox.background1);
        assert_eq!(mine.secondary, gruvbox.secondary);
        assert_eq!(themes.len(), BUILTIN_THEMES.len() + 1);
    }

    #[test]
    fn without_extends_a_theme_starts_from_nord() {
        let (themes, _) = themes("[themes.mine]\nred = \"#000\"\n");
        let mine = named(&themes, "mine");
        assert_eq!(mine.background1, Theme::nord().background1);
        assert_eq!(mine.red, Color::Rgb(0, 0, 0));
    }

    #[test]
    fn inheritance_chains_work_in_any_file_order() {
        let (themes, problems) = themes(
            "[themes.c]\nextends = \"b\"\nblue = \"#000003\"\n\
             [themes.b]\nextends = \"a\"\ngreen = \"#000002\"\n\
             [themes.a]\nextends = \"dooit-catppuccin\"\nred = \"#000001\"\n",
        );
        assert!(problems.is_empty(), "{problems:?}");
        let c = named(&themes, "c");
        assert_eq!(c.red, Color::Rgb(0, 0, 1));
        assert_eq!(c.green, Color::Rgb(0, 0, 2));
        assert_eq!(c.blue, Color::Rgb(0, 0, 3));
        // catppuccin's secondary is its blue, but `secondary` isn't listed,
        // so it stays catppuccin's value
        let catppuccin = Theme::builtin("dooit-catppuccin").unwrap();
        assert_eq!(c.secondary, catppuccin.secondary);
        assert_eq!(c.background1, catppuccin.background1);
    }

    #[test]
    fn colour_names_resolve_in_the_theme_being_built() {
        let (themes, problems) = themes(
            "[themes.mine]\nextends = \"dooit-gruvbox\"\nsecondary = \"orange\"\n\
             orange = \"#123456\"\nprimary = \"secondary\"\nred = \"purple\"\n",
        );
        assert!(problems.is_empty(), "{problems:?}");
        let mine = named(&themes, "mine");
        let orange = Color::Rgb(0x12, 0x34, 0x56);
        assert_eq!(mine.orange, orange);
        assert_eq!(mine.secondary, orange);
        assert_eq!(mine.primary, orange);
        // not listed here: the parent's
        assert_eq!(mine.red, Theme::builtin("dooit-gruvbox").unwrap().purple);
    }

    #[test]
    fn extends_loops_are_reported_and_broken() {
        let (themes, problems) = themes(
            "theme = \"a\"\n[themes.a]\nextends = \"b\"\nred = \"#000001\"\n\
             [themes.b]\nextends = \"a\"\ngreen = \"#000002\"\n",
        );
        assert_eq!(
            problems,
            [
                "themes.b.extends (line 6): themes extend each other in a loop (a → b → a), \
              so 'b' extends dooit-nord instead"
            ]
        );
        let a = named(&themes, "a");
        assert_eq!(a.red, Color::Rgb(0, 0, 1));
        assert_eq!(a.green, Color::Rgb(0, 0, 2));
        assert_eq!(a.blue, Theme::nord().blue);
    }

    #[test]
    fn a_longer_loop_is_reported_once() {
        let (_, problems) = themes(
            "[themes.a]\nextends = \"b\"\n[themes.b]\nextends = \"c\"\n[themes.c]\nextends = \"a\"\n",
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("(a → b → c → a)"), "{problems:?}");
    }

    #[test]
    fn colour_loops_are_reported_and_fall_back_to_the_parent() {
        let (themes, problems) = themes(
            "[themes.mine]\nprimary = \"secondary\"\nsecondary = \"primary\"\nred = \"red\"\n",
        );
        assert_eq!(
            problems,
            [
                "themes.mine.secondary (line 3): colors refer to each other in a loop \
                 (primary → secondary → primary)",
                "themes.mine.red (line 4): 'red' refers to itself",
            ]
        );
        let mine = named(&themes, "mine");
        let nord = Theme::nord();
        assert_eq!(mine.secondary, nord.secondary);
        assert_eq!(mine.primary, nord.secondary);
        assert_eq!(mine.red, nord.red);
    }

    #[test]
    fn build_never_loops_on_an_unchecked_table() {
        let table: Table = toml::from_str(
            "[a]\nextends = \"b\"\n[b]\nextends = \"a\"\n[c]\nprimary = \"secondary\"\nsecondary = \"primary\"\n",
        )
        .unwrap();
        let themes = build(&table);
        assert_eq!(themes.len(), BUILTIN_THEMES.len() + 3);
    }

    #[test]
    fn user_themes_are_valid_theme_names() {
        let (config, problems) = load_str(
            "theme = \"mine\"\n[themes.mine]\nextends = \"dooit-nymph\"\n",
            None,
        );
        assert!(problems.is_empty());
        assert_eq!(config.theme(), "mine");
        let (config, problems) = load_str("theme = \"dooit-nymf\"\n", None);
        assert_eq!(config.theme(), "dooit-nord");
        assert_eq!(
            problems.messages,
            ["theme (line 1): unknown value 'dooit-nymf', did you mean 'dooit-nymph'?"]
        );
    }

    #[test]
    fn bad_colours_suggest_the_closest_name() {
        let (_, problems) = themes(
            "[themes.mine]\nprimary = \"cyna\"\nred = \"#12345\"\nblue = 3\n\
             [todo.effort]\ncolor = \"yelow\"\n",
        );
        assert_eq!(
            problems,
            [
                "themes.mine.primary (line 2): unknown color 'cyna', did you mean 'cyan'?",
                "themes.mine.red (line 3): expected a theme color name or a color like \
                 '#88C0D0', got '#12345'",
                "themes.mine.blue (line 4): expected a color like '#88C0D0', got 3",
                "todo.effort.color (line 6): unknown color 'yelow', did you mean 'yellow'?",
            ]
        );
    }
}

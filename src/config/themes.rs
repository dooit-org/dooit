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

use indexmap::IndexMap;

use super::Config;
use super::problems::{Problems, unknown_message};
use super::values::Color;
use crate::theme::{BUILTIN_THEMES, COLOR_NAMES, Theme};

/// A user theme: each colour (or `extends`) by name, as written
pub type Colors = IndexMap<String, String>;

/// Checks `theme` and every user theme, removing what can't be used so the
/// defaults apply there
pub fn check(config: &mut Config, problems: &mut Problems) {
    let themes = &mut config.themes;
    themes.retain(|name, colors| {
        if BUILTIN_THEMES.contains(&name.as_str()) {
            problems.add(
                &format!("themes.{name}"),
                "is a built-in theme, pick another name",
            );
            return false;
        }
        colors.retain(|key, value| {
            let path = format!("themes.{name}.{key}");
            let wrong = if key == "extends" {
                return true;
            } else if !COLOR_NAMES.contains(&key.as_str()) {
                let valid = std::iter::once("extends").chain(COLOR_NAMES);
                unknown_message("setting", key, valid)
            } else {
                match Color::try_from(value.clone()) {
                    Ok(_) => return true,
                    Err(message) => message,
                }
            };
            problems.add(&path, wrong);
            false
        });
        true
    });

    let names: Vec<String> = themes.keys().cloned().collect();
    let mut all: Vec<&str> = BUILTIN_THEMES.to_vec();
    all.extend(names.iter().map(String::as_str));
    all.sort();

    for name in &names {
        let Some(base) = themes[name].get("extends").cloned() else {
            continue;
        };
        if base == *name || !all.contains(&base.as_str()) {
            let others: Vec<&str> = all.iter().copied().filter(|t| t != name).collect();
            let message = unknown_message("value", &base, others);
            problems.add(&format!("themes.{name}.extends"), message);
            themes[name].shift_remove("extends");
        }
    }

    for name in &names {
        if let Some((at, chain)) = extends_loop(themes, name) {
            let message = format!(
                "themes extend each other in a loop ({}), so '{at}' extends {} instead",
                chain.join(" → "),
                BUILTIN_THEMES[0]
            );
            problems.add(&format!("themes.{at}.extends"), message);
            themes[&at].shift_remove("extends");
        }
    }

    for name in &names {
        let keys: Vec<String> = themes[name].keys().cloned().collect();
        for key in keys {
            if let Some((at, chain)) = color_loop(&themes[name], &key) {
                let message = if chain.len() == 2 {
                    format!("'{at}' refers to itself")
                } else {
                    format!(
                        "colors refer to each other in a loop ({})",
                        chain.join(" → ")
                    )
                };
                problems.add(&format!("themes.{name}.{at}"), message);
                themes[name].shift_remove(&at);
            }
        }
    }

    if !all.contains(&config.theme.as_str()) {
        problems.add("theme", unknown_message("value", &config.theme, all));
        config.theme = BUILTIN_THEMES[0].into();
    }
}

/// Every theme there is: the built-ins, then the user's in file order
pub fn build(themes: &IndexMap<String, Colors>) -> Vec<Theme> {
    let mut built = Theme::builtins();
    for name in themes.keys() {
        build_one(name, themes, &mut built, &mut Vec::new());
    }
    built
}

/// Builds `name` (and what it extends) into `built`, returning it
fn build_one(
    name: &str,
    themes: &IndexMap<String, Colors>,
    built: &mut Vec<Theme>,
    seen: &mut Vec<String>,
) -> Theme {
    if let Some(theme) = built.iter().find(|t| t.name == name) {
        return theme.clone();
    }
    let options = themes.get(name);
    let parent = options
        .and_then(|o| o.get("extends"))
        .filter(|p| !seen.contains(p) && *p != name)
        .map_or(BUILTIN_THEMES[0], String::as_str);
    seen.push(name.to_string());
    let base = build_one(parent, themes, built, seen);

    let mut theme = base.clone();
    theme.name = name.to_string();
    for key in options.into_iter().flat_map(|o| o.keys()) {
        if let Some(color) = resolve(options.unwrap(), &base, key, &mut Vec::new()) {
            theme.set(key, color);
        }
    }
    built.push(theme.clone());
    theme
}

/// The colour `key` gets in a theme with these `options` over `base`
fn resolve(
    options: &Colors,
    base: &Theme,
    key: &str,
    seen: &mut Vec<String>,
) -> Option<ratatui::style::Color> {
    let value = options.get(key)?;
    if let Some(color) = crate::theme::parse_hex(value) {
        return Some(color);
    }
    seen.push(key.to_string());
    let defined_here = options.contains_key(value) && !seen.contains(value);
    if defined_here {
        resolve(options, base, value, seen)
    } else {
        base.get(value)
    }
}

/// If following `extends` from `name` comes back round, the theme whose
/// `extends` closes the loop and the loop itself (`a → b → a`)
fn extends_loop(themes: &IndexMap<String, Colors>, name: &str) -> Option<(String, Vec<String>)> {
    let mut chain = vec![name.to_string()];
    let mut current = name.to_string();
    while let Some(parent) = themes.get(&current).and_then(|t| t.get("extends")) {
        if let Some(start) = chain.iter().position(|c| c == parent) {
            let mut cycle = chain[start..].to_vec();
            cycle.push(parent.clone());
            return Some((current, cycle));
        }
        chain.push(parent.clone());
        current = parent.clone();
    }
    None
}

/// If following colour names from `key` within one theme comes back round,
/// the colour that closes the loop and the loop itself
fn color_loop(colors: &Colors, key: &str) -> Option<(String, Vec<String>)> {
    let mut chain = vec![key.to_string()];
    let mut current = key.to_string();
    loop {
        let value = colors.get(&current)?;
        if value == "extends" || !colors.contains_key(value) {
            return None;
        }
        if let Some(start) = chain.iter().position(|c| c == value) {
            let mut cycle = chain[start..].to_vec();
            cycle.push(value.clone());
            return Some((current, cycle));
        }
        chain.push(value.clone());
        current = value.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load_str;
    use ratatui::style::Color;

    fn themes(text: &str) -> (Vec<Theme>, Vec<String>) {
        let (config, problems) = load_str(text, None);
        (build(&config.themes), problems.messages)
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
        let table: IndexMap<String, Colors> = toml::from_str(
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
        assert_eq!(config.theme, "mine");
        let (config, problems) = load_str("theme = \"dooit-nymf\"\n", None);
        assert_eq!(config.theme, "dooit-nord");
        assert_eq!(
            problems.messages,
            ["theme (line 1): unknown value 'dooit-nymf', did you mean 'dooit-nymph'?"]
        );
    }

    #[test]
    fn bad_colours_are_reported() {
        let (_, problems) = themes(
            "[themes.mine]\nprimary = \"cyna\"\nred = \"#12345\"\nblue = 3\n\
             [todo.effort]\ncolor = \"yelow\"\n",
        );
        assert_eq!(
            problems,
            [
                "themes.mine.primary (line 2): expected a theme color name or a color like \
                 '#88C0D0', got 'cyna'",
                "themes.mine.red (line 3): expected a theme color name or a color like \
                 '#88C0D0', got '#12345'",
                "themes.mine.blue (line 4): invalid type: integer `3`, expected a string",
                "todo.effort.color (line 6): expected a theme color name or a color like \
                 '#88C0D0', got 'yelow'",
            ]
        );
    }
}

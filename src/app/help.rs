//! The help screen's state and contents
//!
//! The rows come from the live key map, so they show whatever the user bound:
//! one group per binding `group` (sorted, the unnamed group first, as in
//! Python), each listing its bindings in key map order with the binding's
//! `help` or else the action's help text. `no_op` bindings without their own
//! help are left out, like Python's `<NOP>` ones.

use super::{App, action_help};

/// One titled table of the help screen
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpGroup {
    /// Empty for bindings without a group
    pub name: String,
    pub rows: Vec<HelpRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpRow {
    /// The key sequence as written in the key map (`<tab>`, `gg`)
    pub keys: String,
    pub description: String,
}

/// The open help screen; key presses go to it until escape closes it
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HelpScreen {
    /// First line shown
    pub scroll: usize,
    /// How far it can scroll, known once it's drawn
    pub max_scroll: usize,
}

impl HelpScreen {
    fn scroll_by(&mut self, lines: isize) {
        self.scroll = self
            .scroll
            .saturating_add_signed(lines)
            .min(self.max_scroll);
    }
}

impl App {
    /// `?`: opens the help screen
    pub(super) fn show_help(&mut self) {
        self.help = Some(HelpScreen::default());
    }

    /// Keys on the help screen: escape closes it, `j`/`k` and the arrows
    /// scroll, anything else does nothing (as in Python)
    pub(super) fn help_key(&mut self, key: &str) {
        let Some(help) = &mut self.help else {
            return;
        };
        match key {
            "escape" => self.help = None,
            "j" | "down" => help.scroll_by(1),
            "k" | "up" => help.scroll_by(-1),
            _ => {}
        }
    }

    /// What the help screen lists, from the current key map
    pub fn help_groups(&self) -> Vec<HelpGroup> {
        let group_of = |b: &crate::keys::Binding| b.group.clone().unwrap_or_default();
        let mut names: Vec<String> = self.keys.bindings().map(|(_, b)| group_of(b)).collect();
        names.sort();
        names.dedup();

        names
            .into_iter()
            .map(|name| {
                let rows = self
                    .keys
                    .bindings()
                    .filter(|(_, b)| group_of(b) == name)
                    .filter(|(_, b)| b.action != "no_op" || b.help.is_some())
                    .map(|(keys, b)| HelpRow {
                        keys: keys.to_string(),
                        description: b
                            .help
                            .clone()
                            .unwrap_or_else(|| self.action_description(&b.action))
                            .trim_matches('\n')
                            .to_string(),
                    })
                    .collect();
                HelpGroup { name, rows }
            })
            .collect()
    }

    /// An action's help text (a Lua action's `help`); the name itself when
    /// it has none, like Python
    pub fn action_description(&self, action: &str) -> String {
        if let Some(help) = action_help(action) {
            return help.to_string();
        }
        let lua = self.lua.as_ref();
        let lua_help = lua.and_then(|lua| crate::lua::hooks(lua).action(action)?.help.clone());
        lua_help.unwrap_or_else(|| action.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Binding, KeyMap};
    use crate::store::Store;

    fn app() -> App {
        App::new(Store::open_in_memory().unwrap())
    }

    #[test]
    fn default_keys_are_one_unnamed_group_in_default_order() {
        let groups = app().help_groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "");
        let first = &groups[0].rows[0];
        assert_eq!(first.keys, "<tab>");
        assert_eq!(
            first.description,
            "Switch focus between the workspace and the todo list"
        );
        assert_eq!(groups[0].rows.last().unwrap().keys, "?");
        assert_eq!(groups[0].rows.len(), crate::config::defaults().keys.len());
    }

    #[test]
    fn user_bindings_show_with_their_help_and_group() {
        let mut app = app();
        app.keys = KeyMap::new();
        app.keys.bind("j", Binding::action("move_down"));
        app.keys.bind(
            "<ctrl+t>",
            Binding {
                help: Some("Next theme".into()),
                group: Some("Looks".into()),
                ..Binding::action("no_op")
            },
        );
        app.keys.bind(
            "x",
            Binding {
                group: Some("Alpha".into()),
                ..Binding::action("no_op")
            },
        );
        app.keys.bind("q", Binding::action("quit"));

        let groups = app.help_groups();
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        // a group of only bare no_op bindings still gets its (empty) table
        assert_eq!(names, ["", "Alpha", "Looks"]);
        let keys: Vec<&str> = groups[0].rows.iter().map(|r| r.keys.as_str()).collect();
        assert_eq!(keys, ["j", "q"]);
        assert!(groups[1].rows.is_empty());
        assert_eq!(
            groups[2].rows,
            [HelpRow {
                keys: "<ctrl+t>".into(),
                description: "Next theme".into()
            }]
        );
    }

    #[test]
    fn escape_closes_and_j_k_scroll_within_bounds() {
        let mut app = app();
        app.handle_key("?");
        assert!(app.help.is_some());
        app.help.as_mut().unwrap().max_scroll = 2;

        for key in ["j", "down", "j", "j"] {
            app.handle_key(key);
        }
        assert_eq!(app.help.unwrap().scroll, 2);
        for key in ["k", "up", "k"] {
            app.handle_key(key);
        }
        assert_eq!(app.help.unwrap().scroll, 0);

        // other keys don't reach the trees
        app.handle_key("ctrl+q");
        assert!(!app.should_quit);
        app.handle_key("escape");
        assert!(app.help.is_none());
    }
}

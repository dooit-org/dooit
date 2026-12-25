//! Every action a key can run: its name, help text and arguments
//!
//! The one list both the key engine and the config loader read, so a
//! `[keys]` entry can be checked (name and arguments) before it's bound.
//! Later tickets add their actions here (`toggle_workspaces`, ...).

use crate::config::problems::unknown_message;

/// An action keys can be bound to
#[derive(Debug)]
pub struct Action {
    pub name: &'static str,
    /// What the help screen says; Python's docstrings, so it reads the same
    pub help: &'static str,
    /// Its arguments, in order; optional ones come last
    pub params: &'static [Param],
}

/// One argument of an action; arguments are always text
#[derive(Debug)]
pub struct Param {
    pub name: &'static str,
    pub required: bool,
    pub values: Values,
}

/// What an argument may be
#[derive(Debug)]
pub enum Values {
    Any,
    /// One of these words
    OneOf(&'static [&'static str]),
    /// The name of a theme (built-in or the user's), known only once the
    /// config is loaded
    Theme,
}

const fn action(name: &'static str, help: &'static str) -> Action {
    Action {
        name,
        help,
        params: &[],
    }
}

/// The column names `edit` takes: any todo column (workspaces only have
/// `description`, which the action reports when it runs)
const COLUMNS: &[&str] = &[
    "status",
    "description",
    "due",
    "urgency",
    "effort",
    "recurrence",
];

const LEVELS: &[&str] = &["info", "warning", "error"];

/// Every action, in the order the Python API lists them
pub const ACTIONS: &[Action] = &[
    action(
        "switch_focus",
        "Switch focus between the workspace and the todo list",
    ),
    action(
        "toggle_workspaces",
        "Hide or show the workspace list; the todos take the full width",
    ),
    action("move_down", "Move the cursor down in the focused list"),
    action("move_up", "Move the cursor up in the focused list"),
    action("go_to_top", "Move the cursor to the top of the list"),
    action("go_to_bottom", "Move the cursor to the bottom of the list"),
    action(
        "edit_description",
        "Start editing the description of the focused item",
    ),
    action("edit_due", "Start editing the due date of the todo"),
    action(
        "edit_recurrence",
        "Start editing the recurrence of the todo",
    ),
    action("edit_effort", "Start editing the effort of the todo"),
    Action {
        name: "edit",
        help: "Start editing a property of the focused item",
        params: &[Param {
            name: "column",
            required: true,
            values: Values::OneOf(COLUMNS),
        }],
    },
    action("add_sibling", "Add a sibling to highlighted item"),
    action("add_child_node", "Add a child to the highlighted item"),
    action("remove_node", "Remove the highlighted item"),
    action("shift_up", "Shift the highlighted item up"),
    action("shift_down", "Shift the highlighted item down"),
    action(
        "toggle_expand",
        "Toggle the expansion of the highlighted item",
    ),
    action(
        "toggle_expand_parent",
        "Toggle the expansion of the parent of the highlighted item",
    ),
    action("toggle_complete", "Toggle the completion of the todo"),
    action("increase_urgency", "Increase the urgency of the todo"),
    action("decrease_urgency", "Decrease the urgency of the todo"),
    action(
        "copy_description_to_clipboard",
        "Copy the description of the focused item to the clipboard",
    ),
    action(
        "copy_model",
        "Copy the current highlighted node to clipboard",
    ),
    action(
        "paste_model_below",
        "Paste the copied node in the list (puts below the highlighted)",
    ),
    action(
        "paste_model_above",
        "Paste the copied node in the list (puts above the highlighted)",
    ),
    action("start_search", "Start a search within the list"),
    action(
        "start_sort",
        "Start sorting the siblings of the highlighted item",
    ),
    action("show_help", "Show the help screen"),
    Action {
        name: "notify",
        help: "Show a message in the bar",
        params: &[
            Param {
                name: "message",
                required: true,
                values: Values::Any,
            },
            Param {
                name: "level",
                required: false,
                values: Values::OneOf(LEVELS),
            },
        ],
    },
    Action {
        name: "set_theme",
        help: "Switch to another theme",
        params: &[Param {
            name: "name",
            required: true,
            values: Values::Theme,
        }],
    },
    action(
        "ticker_resume",
        "Start the ticker's stopwatch, or carry on after a pause",
    ),
    action(
        "ticker_stop",
        "Pause the ticker's stopwatch, or reset it when paused",
    ),
    action("quit", "Quit dooit"),
    action("no_op", "Do nothing"),
];

/// An action by name
pub fn find_action(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.name == name)
}

/// The help text of an action
pub fn action_help(name: &str) -> Option<&'static str> {
    find_action(name).map(|a| a.help)
}

impl Action {
    /// Whether `args` suit this action, given the themes there are; the
    /// message says what's wrong
    pub fn check_args(&self, args: &[String], themes: &[&str]) -> Result<(), String> {
        let required = self.params.iter().filter(|p| p.required).count();
        let most = self.params.len();
        if args.len() < required || args.len() > most {
            return Err(self.arity_message(args.len()));
        }
        for (param, arg) in self.params.iter().zip(args) {
            let values = match param.values {
                Values::Any => continue,
                Values::OneOf(values) => values,
                Values::Theme => themes,
            };
            if !values.contains(&arg.as_str()) {
                let message = unknown_message("value", arg, values.iter().copied());
                return Err(format!("{} of '{}': {message}", param.name, self.name));
            }
        }
        Ok(())
    }

    fn arity_message(&self, given: usize) -> String {
        let names: Vec<String> = self
            .params
            .iter()
            .map(|p| {
                if p.required {
                    p.name.to_string()
                } else {
                    format!("[{}]", p.name)
                }
            })
            .collect();
        let takes = if names.is_empty() {
            "takes no args".to_string()
        } else {
            format!("takes args = [{}]", names.join(", "))
        };
        format!("'{}' {takes}, got {given}", self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn argument_counts_are_checked() {
        let edit = find_action("edit").unwrap();
        assert!(edit.check_args(&args(&["due"]), &[]).is_ok());
        assert_eq!(
            edit.check_args(&[], &[]),
            Err("'edit' takes args = [column], got 0".into())
        );
        assert_eq!(
            find_action("quit").unwrap().check_args(&args(&["x"]), &[]),
            Err("'quit' takes no args, got 1".into())
        );

        let notify = find_action("notify").unwrap();
        assert!(notify.check_args(&args(&["hi"]), &[]).is_ok());
        assert!(notify.check_args(&args(&["hi", "error"]), &[]).is_ok());
        assert_eq!(
            notify.check_args(&args(&["a", "b", "c"]), &[]),
            Err("'notify' takes args = [message, [level]], got 3".into())
        );
    }

    #[test]
    fn choices_suggest_the_closest_value() {
        let edit = find_action("edit").unwrap();
        assert_eq!(
            edit.check_args(&args(&["descripton"]), &[]),
            Err("column of 'edit': unknown value 'descripton', did you mean 'description'?".into())
        );
    }

    #[test]
    fn set_theme_takes_a_theme_that_exists() {
        let set_theme = find_action("set_theme").unwrap();
        let themes = ["dooit-nord", "mine"];
        assert!(set_theme.check_args(&args(&["mine"]), &themes).is_ok());
        assert_eq!(
            set_theme.check_args(&args(&["dooit-nrod"]), &themes),
            Err(
                "name of 'set_theme': unknown value 'dooit-nrod', did you mean 'dooit-nord'?"
                    .into()
            )
        );
        assert_eq!(
            set_theme.check_args(&[], &themes),
            Err("'set_theme' takes args = [name], got 0".into())
        );
    }

    #[test]
    fn edit_takes_every_todo_column() {
        let names: Vec<&str> = crate::format::TodoColumn::ALL
            .iter()
            .map(|c| c.name())
            .collect();
        assert_eq!(names, COLUMNS);
    }
}

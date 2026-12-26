//! Every action a key can run, with its help text
//!
//! The one list both the key engine and the config loader read, so a
//! `[keys]` entry's action name is checked before it's bound. Arguments are
//! checked when the key runs.

use strum::{EnumIter, EnumMessage, EnumString, IntoStaticStr, VariantNames};

/// An action keys can be bound to, in the order the Python API lists them;
/// the message is what the help screen says (Python's docstrings, so it
/// reads the same)
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    EnumIter,
    EnumMessage,
    EnumString,
    IntoStaticStr,
    VariantNames,
)]
#[strum(serialize_all = "snake_case")]
pub enum Action {
    #[strum(message = "Switch focus between the workspace and the todo list")]
    SwitchFocus,
    #[strum(message = "Hide or show the workspace list; the todos take the full width")]
    ToggleWorkspaces,
    #[strum(message = "Move the cursor down in the focused list")]
    MoveDown,
    #[strum(message = "Move the cursor up in the focused list")]
    MoveUp,
    #[strum(message = "Move the cursor to the top of the list")]
    GoToTop,
    #[strum(message = "Move the cursor to the bottom of the list")]
    GoToBottom,
    #[strum(message = "Start editing the description of the focused item")]
    EditDescription,
    #[strum(message = "Start editing the due date of the todo")]
    EditDue,
    #[strum(message = "Start editing the recurrence of the todo")]
    EditRecurrence,
    #[strum(message = "Start editing the effort of the todo")]
    EditEffort,
    /// args: `column`, a todo column name
    #[strum(message = "Start editing a property of the focused item")]
    Edit,
    #[strum(message = "Add a sibling to highlighted item")]
    AddSibling,
    #[strum(message = "Add a child to the highlighted item")]
    AddChildNode,
    #[strum(message = "Remove the highlighted item")]
    RemoveNode,
    #[strum(message = "Shift the highlighted item up")]
    ShiftUp,
    #[strum(message = "Shift the highlighted item down")]
    ShiftDown,
    #[strum(message = "Toggle the expansion of the highlighted item")]
    ToggleExpand,
    #[strum(message = "Toggle the expansion of the parent of the highlighted item")]
    ToggleExpandParent,
    #[strum(message = "Toggle the completion of the todo")]
    ToggleComplete,
    #[strum(message = "Increase the urgency of the todo")]
    IncreaseUrgency,
    #[strum(message = "Decrease the urgency of the todo")]
    DecreaseUrgency,
    #[strum(message = "Copy the description of the focused item to the clipboard")]
    CopyDescriptionToClipboard,
    #[strum(message = "Copy the current highlighted node to clipboard")]
    CopyModel,
    #[strum(message = "Paste the copied node in the list (puts below the highlighted)")]
    PasteModelBelow,
    #[strum(message = "Paste the copied node in the list (puts above the highlighted)")]
    PasteModelAbove,
    #[strum(message = "Start a search within the list")]
    StartSearch,
    #[strum(message = "Start sorting the siblings of the highlighted item")]
    StartSort,
    #[strum(message = "Show the help screen")]
    ShowHelp,
    /// args: `message`, then optionally a notification level
    #[strum(message = "Show a message in the bar")]
    Notify,
    /// args: a theme name
    #[strum(message = "Switch to another theme")]
    SetTheme,
    #[strum(message = "Start the ticker's stopwatch, or carry on after a pause")]
    TickerResume,
    #[strum(message = "Pause the ticker's stopwatch, or reset it when paused")]
    TickerStop,
    #[strum(message = "Quit dooit")]
    Quit,
    #[strum(message = "Do nothing")]
    NoOp,
}

/// The help screen's sections for built-in actions, in order
pub const GROUPS: [&str; 7] = [
    "Moving around",
    "Editing",
    "Tree",
    "Completing and urgency",
    "Copy and paste",
    "Search and sort",
    "Other",
];

impl Action {
    /// Its section of the help screen (`GROUPS`)
    pub fn group(self) -> &'static str {
        use Action::*;
        GROUPS[match self {
            SwitchFocus | ToggleWorkspaces | MoveDown | MoveUp | GoToTop | GoToBottom => 0,
            EditDescription | EditDue | EditRecurrence | EditEffort | Edit => 1,
            AddSibling | AddChildNode | RemoveNode | ShiftUp | ShiftDown | ToggleExpand
            | ToggleExpandParent => 2,
            ToggleComplete | IncreaseUrgency | DecreaseUrgency => 3,
            CopyDescriptionToClipboard | CopyModel | PasteModelBelow | PasteModelAbove => 4,
            StartSearch | StartSort => 5,
            ShowHelp | Notify | SetTheme | TickerResume | TickerStop | Quit | NoOp => 6,
        }]
    }
}

/// The help text of a built-in action
pub fn action_help(name: &str) -> Option<&'static str> {
    name.parse::<Action>().ok()?.get_message()
}

#[cfg(test)]
mod tests {
    use strum::IntoEnumIterator;

    use super::*;

    #[test]
    fn every_action_has_help_and_round_trips_by_name() {
        for action in Action::iter() {
            assert!(action.get_message().is_some(), "{action:?}");
            let name: &str = action.into();
            assert_eq!(name.parse(), Ok(action));
        }
        assert_eq!(
            action_help("go_to_top"),
            Some("Move the cursor to the top of the list")
        );
    }
}

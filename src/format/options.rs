//! The column settings (`[todo.*]`, `[workspace.description]`), as serde
//! reads them from the config
//!
//! Colours stay names here and are looked up in `app.theme` when drawing, so
//! `set_theme` recolours every column.

use serde::Deserialize;
use strum::VariantNames;

use crate::config::values::{COUNTS, Color, DESCRIPTION, Strftime, Template, VALUE, style};
use crate::markup::TextStyle;

/// Text with its own style: a status letter, an icon
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyledText {
    pub text: Option<String>,
    pub color: Option<Color>,
    pub bg: Option<Color>,
    pub bold: Option<bool>,
}

impl StyledText {
    pub fn style(&self) -> TextStyle {
        style(&self.color, &self.bg, self.bold)
    }
}

/// Something per todo status
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerStatus<T> {
    pub pending: T,
    pub completed: T,
    pub overdue: T,
}

/// `[todo.due]`
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DueFormat {
    /// strftime for the date
    pub date_format: Strftime,
    /// strftime for the time, added after a space when it isn't midnight;
    /// empty to never show it
    pub time_format: Strftime,
    /// `%b %d`, plus ` '%y` when it isn't this year, instead of `date_format`
    pub casual: bool,
    /// `Today`, `Tomorrow`, `in 3 days`, `5 days ago` within a week of now
    pub relative: bool,
    /// What a date that's today shows instead (its text, if given), over
    /// the column's style
    pub today: Option<StyledText>,
    /// Before the date, by the todo's status
    pub icons: PerStatus<StyledText>,
    pub color: Option<Color>,
    pub bg: Option<Color>,
    pub bold: Option<bool>,
}

/// `[todo.urgency]`
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UrgencyFormat {
    pub icons: [String; 4],
    pub colors: [Color; 4],
    /// Urgency 1, the default, shows as an empty cell
    pub hide_lowest: bool,
    /// For every level
    pub bold: Option<bool>,
    pub bg: Option<Color>,
}

/// `[todo.effort]` and `[todo.recurrence]`: an icon before the value
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconFormat {
    pub icon: String,
    /// The style goes on the icon only; the value stays plain
    pub style_icon_only: bool,
    /// Effort only: whether 0 shows
    #[serde(default)]
    pub show_zero: bool,
    pub color: Option<Color>,
    pub bg: Option<Color>,
    pub bold: Option<bool>,
}

/// Which sub-items make a workspace use `format_with_children`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, VariantNames)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Children {
    /// Todos or sub-workspaces
    #[default]
    Any,
    Todos,
    Workspaces,
}

/// `[todo.description]` and `[workspace.description]`
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescriptionFormat {
    /// The template for items with nothing nested: `{description}`
    pub format: Template<DESCRIPTION>,
    /// The template for items with children, with counts
    pub format_with_children: Option<Template<COUNTS>>,
    /// The colour of `@tags`, if they're highlighted
    pub highlight_tags: Option<Color>,
    /// What a tag shows: `{}` is the tag without its `@`
    pub tag_format: Template<VALUE>,
    /// The colour of links (also underlined and italic), if highlighted
    pub highlight_links: Option<Color>,
    #[serde(default)]
    pub strike_completed: bool,
    #[serde(default)]
    pub dim_completed: bool,
    /// Workspaces only
    #[serde(default)]
    pub children: Children,
}

/// `[todo.*]`
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TodoFormats {
    pub status: PerStatus<StyledText>,
    pub due: DueFormat,
    pub urgency: UrgencyFormat,
    pub effort: IconFormat,
    pub recurrence: IconFormat,
    pub description: DescriptionFormat,
}

/// `[workspace.*]`
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceFormats {
    pub description: DescriptionFormat,
}

/// Every column's settings
#[derive(Clone, Debug, PartialEq)]
pub struct Formats {
    pub todo: TodoFormats,
    pub workspace: WorkspaceFormats,
    /// What an empty cell shows (`[layout] empty`)
    pub empty: String,
}

impl Default for Formats {
    /// `default.toml`'s
    fn default() -> Self {
        crate::config::defaults().formats()
    }
}

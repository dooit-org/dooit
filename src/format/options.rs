//! The column settings (`[todo.*]`, `[workspace.description]`), read once
//! from the checked config
//!
//! Colours stay names here and are looked up in `app.theme` when drawing, so
//! `set_theme` recolours every column. `Formats::default()` is what
//! `default.toml` says (a test keeps the two in step), which is the Python
//! version's look.

use ratatui::style::Modifier;
use toml::{Table, Value};

use crate::markup::{Markup, TextStyle};

/// Text with its own style: a status letter, an icon
#[derive(Clone, Debug, PartialEq)]
pub struct StyledText {
    pub text: String,
    pub style: TextStyle,
}

impl StyledText {
    fn new(text: &str, color: &str, bold: bool) -> Self {
        StyledText {
            text: text.into(),
            style: TextStyle::from_settings(Some(color), None, Some(bold)),
        }
    }
}

/// Something per todo status
#[derive(Clone, Debug, PartialEq)]
pub struct PerStatus<T> {
    pub pending: T,
    pub completed: T,
    pub overdue: T,
}

/// `[todo.due]`
#[derive(Clone, Debug, PartialEq)]
pub struct DueFormat {
    /// strftime for the date
    pub date_format: String,
    /// strftime for the time, added after a space when it isn't midnight;
    /// empty to never show it
    pub time_format: String,
    /// `%b %d`, plus ` '%y` when it isn't this year, instead of `date_format`
    pub casual: bool,
    pub style: TextStyle,
    /// What a date that's today shows instead, over `style`
    pub today: Option<Today>,
    /// Before the date, by the todo's status
    pub icons: PerStatus<StyledText>,
}

/// `[todo.due] today`
#[derive(Clone, Debug, PartialEq)]
pub struct Today {
    /// Replaces the date when given
    pub text: Option<String>,
    pub style: TextStyle,
}

/// `[todo.urgency]`
#[derive(Clone, Debug, PartialEq)]
pub struct UrgencyFormat {
    pub icons: [String; 4],
    pub colors: [String; 4],
    /// `bold` and `bg`, for every level
    pub style: TextStyle,
}

/// `[todo.effort]` and `[todo.recurrence]`: an icon before the value
#[derive(Clone, Debug, PartialEq)]
pub struct IconFormat {
    pub icon: String,
    pub style: TextStyle,
    /// The style goes on the icon only; the value stays plain
    pub style_icon_only: bool,
    /// Effort only: whether 0 shows
    pub show_zero: bool,
}

/// Which sub-items make a workspace use `format_with_children`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Children {
    /// Todos or sub-workspaces
    Any,
    Todos,
    Workspaces,
}

/// `[todo.description]` and `[workspace.description]`
#[derive(Clone, Debug, PartialEq)]
pub struct DescriptionFormat {
    /// The template for items with nothing nested: `{description}`
    pub format: Markup,
    /// The template for items with children, with counts
    pub format_with_children: Option<Markup>,
    /// The colour of `@tags`, if they're highlighted
    pub highlight_tags: Option<String>,
    /// What a tag shows: `{}` is the tag without its `@`
    pub tag_format: Markup,
    /// The colour of links (also underlined and italic), if highlighted
    pub highlight_links: Option<String>,
    pub strike_completed: bool,
    pub dim_completed: bool,
    pub children: Children,
}

/// Every column's settings
#[derive(Clone, Debug, PartialEq)]
pub struct Formats {
    pub status: PerStatus<StyledText>,
    pub due: DueFormat,
    pub urgency: UrgencyFormat,
    pub effort: IconFormat,
    pub recurrence: IconFormat,
    pub todo_description: DescriptionFormat,
    pub workspace_description: DescriptionFormat,
}

impl Default for DescriptionFormat {
    fn default() -> Self {
        DescriptionFormat {
            format: Markup::parse("{description}"),
            format_with_children: None,
            highlight_tags: None,
            tag_format: Markup::parse("@{}"),
            highlight_links: None,
            strike_completed: false,
            dim_completed: false,
            children: Children::Any,
        }
    }
}

impl Default for Formats {
    fn default() -> Self {
        let bold = TextStyle::default().with(Modifier::BOLD);
        let icon = StyledText::new;
        Formats {
            status: PerStatus {
                pending: icon("o", "yellow", true),
                completed: icon("x", "green", true),
                overdue: icon("!", "red", true),
            },
            due: DueFormat {
                date_format: "%Y-%m-%d".into(),
                time_format: "(%H:%M)".into(),
                casual: false,
                style: TextStyle::default(),
                today: None,
                icons: PerStatus {
                    pending: StyledText {
                        text: String::new(),
                        style: TextStyle::fg("yellow"),
                    },
                    completed: StyledText {
                        text: String::new(),
                        style: TextStyle::fg("green"),
                    },
                    overdue: StyledText {
                        text: String::new(),
                        style: TextStyle::fg("red"),
                    },
                },
            },
            urgency: UrgencyFormat {
                icons: ["!1", "!2", "!3", "!4"].map(String::from),
                colors: ["green", "yellow", "orange", "red"].map(String::from),
                style: bold,
            },
            effort: IconFormat {
                icon: String::new(),
                style: TextStyle::default(),
                style_icon_only: false,
                show_zero: true,
            },
            recurrence: IconFormat {
                icon: String::new(),
                style: TextStyle::default(),
                style_icon_only: false,
                show_zero: true,
            },
            todo_description: DescriptionFormat::default(),
            workspace_description: DescriptionFormat::default(),
        }
    }
}

/// Reads a section of a checked config: values have the right type, but any
/// may be missing, so each falls back to the default
struct Section<'a>(Option<&'a Table>);

impl<'a> Section<'a> {
    fn get(&self, key: &str) -> Option<&'a Value> {
        self.0?.get(key)
    }

    fn sub(&self, key: &str) -> Section<'a> {
        Section(self.get(key).and_then(Value::as_table))
    }

    fn str(&self, key: &str) -> Option<&'a str> {
        self.get(key).and_then(Value::as_str)
    }

    fn string(&self, key: &str, default: &str) -> String {
        self.str(key).unwrap_or(default).to_string()
    }

    fn bool(&self, key: &str, default: bool) -> bool {
        self.get(key).and_then(Value::as_bool).unwrap_or(default)
    }

    /// `color`, `bg` and `bold`
    fn style(&self) -> TextStyle {
        TextStyle::from_settings(
            self.str("color"),
            self.str("bg"),
            self.get("bold").and_then(Value::as_bool),
        )
    }

    fn styled(&self, default: &StyledText) -> StyledText {
        StyledText {
            text: self.string("text", &default.text),
            style: if self.0.is_some() {
                self.style()
            } else {
                default.style.clone()
            },
        }
    }

    fn per_status(&self, default: &PerStatus<StyledText>) -> PerStatus<StyledText> {
        PerStatus {
            pending: self.sub("pending").styled(&default.pending),
            completed: self.sub("completed").styled(&default.completed),
            overdue: self.sub("overdue").styled(&default.overdue),
        }
    }

    fn four(&self, key: &str, default: &[String; 4]) -> [String; 4] {
        let items: Option<Vec<String>> = self.get(key).and_then(Value::as_array).map(|items| {
            items
                .iter()
                .filter_map(|i| i.as_str().map(String::from))
                .collect()
        });
        items
            .and_then(|items| items.try_into().ok())
            .unwrap_or_else(|| default.clone())
    }

    fn icon(&self, default: &IconFormat) -> IconFormat {
        IconFormat {
            icon: self.string("icon", &default.icon),
            style: self.style(),
            style_icon_only: self.bool("style_icon_only", default.style_icon_only),
            show_zero: self.bool("show_zero", default.show_zero),
        }
    }

    fn description(&self) -> DescriptionFormat {
        let default = DescriptionFormat::default();
        DescriptionFormat {
            format: self.str("format").map_or(default.format, Markup::parse),
            format_with_children: self.str("format_with_children").map(Markup::parse),
            highlight_tags: self.str("highlight_tags").map(String::from),
            tag_format: self
                .str("tag_format")
                .map_or(default.tag_format, Markup::parse),
            highlight_links: self.str("highlight_links").map(String::from),
            strike_completed: self.bool("strike_completed", default.strike_completed),
            dim_completed: self.bool("dim_completed", default.dim_completed),
            children: match self.str("children") {
                Some("todos") => Children::Todos,
                Some("workspaces") => Children::Workspaces,
                _ => Children::Any,
            },
        }
    }
}

impl Formats {
    /// The settings in `[todo]` and `[workspace]` of a checked config
    pub fn from_config(todo: Option<&Table>, workspace: Option<&Table>) -> Self {
        let default = Formats::default();
        let todo = Section(todo);
        let due = todo.sub("due");
        let urgency = todo.sub("urgency");
        Formats {
            status: todo.sub("status").per_status(&default.status),
            due: DueFormat {
                date_format: due.string("date_format", &default.due.date_format),
                time_format: due.string("time_format", &default.due.time_format),
                casual: due.bool("casual", default.due.casual),
                style: due.style(),
                today: due.get("today").map(|_| Today {
                    text: due.sub("today").str("text").map(String::from),
                    style: due.sub("today").style(),
                }),
                icons: due.sub("icons").per_status(&default.due.icons),
            },
            urgency: UrgencyFormat {
                icons: urgency.four("icons", &default.urgency.icons),
                colors: urgency.four("colors", &default.urgency.colors),
                style: TextStyle::from_settings(
                    None,
                    urgency.str("bg"),
                    urgency.get("bold").and_then(Value::as_bool),
                ),
            },
            effort: todo.sub("effort").icon(&default.effort),
            recurrence: todo.sub("recurrence").icon(&default.recurrence),
            todo_description: todo.sub("description").description(),
            workspace_description: Section(workspace).sub("description").description(),
        }
    }
}

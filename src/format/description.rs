//! The description column: tags, links, completed styling and the
//! `format` / `format_with_children` templates
//!
//! The description itself is always plain text: it's split into tags, links
//! and the rest, styled, and only then put into the template (whose own
//! markup was read from the config), so brackets a user typed never turn
//! into styles.

use ratatui::style::Modifier;

use super::options::{Children, DescriptionFormat};
use crate::markup::{Markup, TextStyle};

/// What the counts in `format_with_children` are made of
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Completed child todos
    pub done: usize,
    /// Child todos (a workspace's top-level todos)
    pub total: usize,
    /// Sub-workspaces (always 0 for a todo)
    pub workspaces: usize,
}

impl Counts {
    fn has_children(self, children: Children) -> bool {
        match children {
            Children::Any => self.total > 0 || self.workspaces > 0,
            Children::Todos => self.total > 0,
            Children::Workspaces => self.workspaces > 0,
        }
    }

    /// A count by its placeholder name
    fn get(self, name: &str) -> Option<usize> {
        Some(match name {
            "done" => self.done,
            "total" => self.total,
            "remaining" => self.total - self.done,
            "percent" => percent(self.done, self.total),
            "workspaces" => self.workspaces,
            _ => return None,
        })
    }
}

/// `100 * done / total` rounded half to even, like Python's `round`
pub fn percent(done: usize, total: usize) -> usize {
    if total == 0 {
        return 0;
    }
    let (quotient, remainder) = (100 * done / total, 100 * done % total);
    match (2 * remainder).cmp(&total) {
        std::cmp::Ordering::Greater => quotient + 1,
        std::cmp::Ordering::Equal if quotient % 2 == 1 => quotient + 1,
        _ => quotient,
    }
}

impl DescriptionFormat {
    /// The formatted description; `counts` is only asked for when
    /// `format_with_children` is set
    pub fn render(
        &self,
        description: &str,
        completed: bool,
        counts: impl FnOnce() -> Counts,
    ) -> Markup {
        let text = self.styled_description(description, completed);
        let (template, counts) = match &self.format_with_children {
            Some(with_children) => {
                let counts = counts();
                if counts.has_children(self.children) {
                    (&with_children.0, counts)
                } else {
                    (&self.format.0, counts)
                }
            }
            None => (&self.format.0, Counts::default()),
        };
        template.fill(|name| match name {
            "description" => Some(text.clone()),
            _ => counts.get(name).map(|n| Markup::plain(n.to_string())),
        })
    }

    /// The description with its tags and links styled, struck or dimmed when
    /// completed
    fn styled_description(&self, description: &str, completed: bool) -> Markup {
        let mut result = Markup::default();
        for part in split(description) {
            match part {
                Part::Text(text) => self.push_links(&mut result, text),
                Part::Tag(name) => {
                    let tag = self
                        .tag_format
                        .fill(|n| n.is_empty().then(|| Markup::plain(name)));
                    match &self.highlight_tags {
                        Some(color) => result.append(tag.over(&TextStyle::fg(&color.0))),
                        None => result.append(tag),
                    }
                }
            }
        }
        if completed && self.strike_completed {
            result = result.stylize(&TextStyle::default().with(Modifier::CROSSED_OUT));
        }
        if completed && self.dim_completed {
            result = result.stylize(&TextStyle::default().with(Modifier::DIM));
        }
        result
    }

    fn push_links(&self, result: &mut Markup, text: &str) {
        let Some(color) = &self.highlight_links else {
            result.push(text, TextStyle::default());
            return;
        };
        let link = TextStyle::fg(&color.0)
            .with(Modifier::UNDERLINED)
            .with(Modifier::ITALIC);
        let mut rest = text;
        while let Some((start, end)) = find_link(rest) {
            result.push(&rest[..start], TextStyle::default());
            result.push(&rest[start..end], link.clone());
            rest = &rest[end..];
        }
        result.push(rest, TextStyle::default());
    }
}

/// A piece of a description
#[derive(Debug, PartialEq)]
enum Part<'a> {
    Text(&'a str),
    /// `@name` at the start of a word, up to the next space; holds `name`
    Tag(&'a str),
}

/// Splits out the tags, like the Python version's `(?<!\S)@\S+`
fn split(description: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut text_from = 0;
    let mut previous: Option<char> = None;
    let mut chars = description.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let word_start = previous.is_none_or(char::is_whitespace);
        let followed = chars.peek().is_some_and(|(_, n)| !n.is_whitespace());
        previous = Some(c);
        if c != '@' || !word_start || !followed {
            continue;
        }
        let end = description[at..]
            .find(char::is_whitespace)
            .map_or(description.len(), |i| at + i);
        if text_from < at {
            parts.push(Part::Text(&description[text_from..at]));
        }
        parts.push(Part::Tag(&description[at + 1..end]));
        text_from = end;
        while chars.peek().is_some_and(|(i, _)| *i < end) {
            previous = chars.next().map(|(_, c)| c);
        }
    }
    if text_from < description.len() {
        parts.push(Part::Text(&description[text_from..]));
    }
    parts
}

/// The first link in `text` as a byte range, matching dooit-extras'
/// `http[s]?://` pattern: the characters after `://` are ASCII letters and
/// digits, `!` and anything from `$` to `_`
fn find_link(text: &str) -> Option<(usize, usize)> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(start) = lower[from..].find("http").map(|i| i + from) {
        let after = &lower[start + 4..];
        let scheme = if after.starts_with("s://") {
            8
        } else if after.starts_with("://") {
            7
        } else {
            0
        };
        if scheme > 0 {
            let body = &text[start + scheme..];
            let length = body
                .find(|c: char| {
                    !(c.is_ascii_alphanumeric() || c == '!' || ('$'..='_').contains(&c))
                })
                .unwrap_or(body.len());
            if length > 0 {
                return Some((start, start + scheme + length));
            }
        }
        from = start + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::values::{Color, Template};

    fn format() -> DescriptionFormat {
        crate::config::defaults().todo.description.clone()
    }

    fn render(f: &DescriptionFormat, text: &str, completed: bool, counts: Counts) -> Markup {
        f.render(text, completed, || counts)
    }

    fn pieces(markup: &Markup) -> Vec<(String, Option<String>, Modifier)> {
        markup
            .pieces
            .iter()
            .map(|p| (p.text.clone(), p.style.fg.clone(), p.style.add))
            .collect()
    }

    fn piece(text: &str, fg: Option<&str>, add: Modifier) -> (String, Option<String>, Modifier) {
        (text.into(), fg.map(String::from), add)
    }

    const NONE: Modifier = Modifier::empty();

    #[test]
    fn the_default_is_the_description_as_typed() {
        let m = render(&format(), "Buy [b]milk[/b] @shop", false, Counts::default());
        assert_eq!(pieces(&m), [piece("Buy [b]milk[/b] @shop", None, NONE)]);
    }

    #[test]
    fn tags_are_found_at_word_starts() {
        assert_eq!(
            split("@a b@c @ @d, x"),
            [
                Part::Tag("a"),
                Part::Text(" b@c @ "),
                Part::Tag("d,"),
                Part::Text(" x"),
            ]
        );
        assert_eq!(split("plain"), [Part::Text("plain")]);
        assert_eq!(split("é @ü"), [Part::Text("é "), Part::Tag("ü")]);
    }

    #[test]
    fn highlighted_tags_take_the_colour() {
        let f = DescriptionFormat {
            highlight_tags: Some(Color("blue".into())),
            ..format()
        };
        let m = render(&f, "Buy @milk now", false, Counts::default());
        assert_eq!(
            pieces(&m),
            [
                piece("Buy ", None, NONE),
                piece("@milk", Some("blue"), NONE),
                piece(" now", None, NONE),
            ]
        );
    }

    #[test]
    fn tag_format_replaces_the_at_sign() {
        let f = DescriptionFormat {
            highlight_tags: Some(Color("primary".into())),
            tag_format: Template(Markup::parse("[bold]󰌪[/] {}")),
            ..format()
        };
        let m = render(&f, "@[x]", false, Counts::default());
        assert_eq!(
            pieces(&m),
            [
                piece("󰌪", Some("primary"), Modifier::BOLD),
                piece(" [x]", Some("primary"), NONE),
            ]
        );
        // without a colour the tag is reformatted but not coloured
        let f = DescriptionFormat {
            tag_format: Template(Markup::parse(" {}")),
            ..format()
        };
        assert_eq!(render(&f, "a @b", false, Counts::default()).text(), "a  b");
    }

    #[test]
    fn links_are_underlined_and_italic() {
        let f = DescriptionFormat {
            highlight_links: Some(Color("cyan".into())),
            ..format()
        };
        let link = Modifier::UNDERLINED | Modifier::ITALIC;
        let m = render(
            &f,
            "see https://x.org/a?b=1 and HTTP://Y.io, not http:// or ftp://z",
            false,
            Counts::default(),
        );
        assert_eq!(
            pieces(&m),
            [
                piece("see ", None, NONE),
                piece("https://x.org/a?b=1", Some("cyan"), link),
                piece(" and ", None, NONE),
                piece("HTTP://Y.io,", Some("cyan"), link),
                piece(" not http:// or ftp://z", None, NONE),
            ]
        );
        // `#` and `~` end a link, as in dooit-extras
        assert_eq!(find_link("http://a.b/c#d"), Some((0, 12)));
        assert_eq!(find_link("xhttp://a~"), Some((1, 9)));
    }

    #[test]
    fn completed_todos_can_be_struck_and_dimmed() {
        let f = DescriptionFormat {
            strike_completed: true,
            highlight_tags: Some(Color("blue".into())),
            ..format()
        };
        let strike = Modifier::CROSSED_OUT;
        let m = render(&f, "a @b", true, Counts::default());
        assert_eq!(
            pieces(&m),
            [piece("a ", None, strike), piece("@b", Some("blue"), strike)]
        );
        // pending ones aren't
        assert_eq!(
            pieces(&render(&f, "a", false, Counts::default())),
            [piece("a", None, NONE)]
        );
        let f = DescriptionFormat {
            dim_completed: true,
            ..f
        };
        assert_eq!(
            pieces(&render(&f, "a", true, Counts::default())),
            [piece("a", None, strike | Modifier::DIM)]
        );
    }

    #[test]
    fn only_the_description_is_struck_not_the_template() {
        let f = DescriptionFormat {
            strike_completed: true,
            format_with_children: Some(Template(Markup::parse(
                "{description}[green] {done}/{total}[/]",
            ))),
            ..format()
        };
        let counts = Counts {
            done: 1,
            total: 2,
            workspaces: 0,
        };
        assert_eq!(
            pieces(&render(&f, "a", true, counts)),
            [
                piece("a", None, Modifier::CROSSED_OUT),
                piece(" 1/2", Some("green"), NONE),
            ]
        );
    }

    #[test]
    fn format_with_children_has_every_count() {
        let f = DescriptionFormat {
            format_with_children: Some(Template(Markup::parse(
                "{description} {done} {total} {remaining} {percent} {workspaces}",
            ))),
            ..format()
        };
        let counts = Counts {
            done: 1,
            total: 3,
            workspaces: 2,
        };
        assert_eq!(render(&f, "a", false, counts).text(), "a 1 3 2 33 2");
        // nothing nested: plain `format`
        assert_eq!(render(&f, "a", false, Counts::default()).text(), "a");
    }

    #[test]
    fn counts_are_only_worked_out_when_needed() {
        let m = format().render("a", false, || panic!("not needed"));
        assert_eq!(m.text(), "a");
    }

    #[test]
    fn which_children_count_for_a_workspace() {
        let with = |children| DescriptionFormat {
            format_with_children: Some(Template(Markup::parse("{description} ({workspaces})"))),
            children,
            ..format()
        };
        let todos_only = Counts {
            done: 0,
            total: 2,
            workspaces: 0,
        };
        let workspaces_only = Counts {
            done: 0,
            total: 0,
            workspaces: 3,
        };
        let shown = |children, counts| render(&with(children), "w", false, counts).text();
        assert_eq!(shown(Children::Any, todos_only), "w (0)");
        assert_eq!(shown(Children::Any, workspaces_only), "w (3)");
        assert_eq!(shown(Children::Workspaces, todos_only), "w");
        assert_eq!(shown(Children::Workspaces, workspaces_only), "w (3)");
        assert_eq!(shown(Children::Todos, todos_only), "w (0)");
        assert_eq!(shown(Children::Todos, workspaces_only), "w");
    }

    #[test]
    fn percent_rounds_like_python() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(2, 3), 67);
        // 12.5 and 37.5 round to even
        assert_eq!(percent(1, 8), 12);
        assert_eq!(percent(3, 8), 38);
        assert_eq!(percent(1, 200), 0);
        assert_eq!(percent(3, 200), 2);
        assert_eq!(percent(5, 5), 100);
    }

    #[test]
    fn brackets_in_a_description_never_become_markup() {
        let f = DescriptionFormat {
            format: Template(Markup::parse("[bold]{description}[/]")),
            highlight_tags: Some(Color("red".into())),
            ..format()
        };
        let m = render(&f, "[green]x[/] @[red]y \\[z]", false, Counts::default());
        assert_eq!(m.text(), "[green]x[/] @[red]y \\[z]");
        assert!(m.pieces[0].style.fg.is_none());
    }
}

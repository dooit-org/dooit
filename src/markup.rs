//! Colour markup in settings: `[green]done[/]`, `[bold primary]{}[/]`
//!
//! A small subset of Rich's markup, for text written in `config.toml`
//! (`format` templates, and the dashboard in ticket 11). Only text from the
//! config is ever parsed: what a user types into dooit (descriptions, tags)
//! is inserted afterwards as plain text, so its brackets stay literal.
//!
//! - A tag is `[` + a lowercase letter, `#` or `/` + anything up to `]`, as in
//!   Rich: `[1/2]` or `[Note]` are plain text. `\[` writes a literal `[`
//!   before something that would be a tag.
//! - Inside a tag: theme colour names and `#hex` (the text colour),
//!   `on <colour>` (the background), `bold`/`b`, `italic`/`i`,
//!   `underline`/`u`, `strike`/`s`, `dim`/`d`, `reverse`/`r`, and `not <one of
//!   those>`.
//! - `[/]` closes the last open tag; `[/bold red]` closes that exact tag.
//!
//! Colours stay names until drawn (`TextStyle::resolve`), so switching themes
//! recolours them.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::config::closest;
use crate::theme::{COLOR_NAMES, Theme, parse_hex};

/// A style whose colours are still setting values (`"primary"`, `"#88C0D0"`)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextStyle {
    pub fg: Option<String>,
    pub bg: Option<String>,
    /// Attributes turned on
    pub add: Modifier,
    /// Attributes turned off (`not bold`, `bold = false`)
    pub sub: Modifier,
}

impl TextStyle {
    /// Just a text colour
    pub fn fg(color: impl Into<String>) -> Self {
        TextStyle {
            fg: Some(color.into()),
            ..TextStyle::default()
        }
    }

    /// The style plus an attribute
    pub fn with(mut self, modifier: Modifier) -> Self {
        self.add |= modifier;
        self.sub.remove(modifier);
        self
    }

    /// The `color`, `bg` and `bold` settings of a styled entry
    pub fn from_settings(color: Option<&str>, bg: Option<&str>, bold: Option<bool>) -> Self {
        let mut style = TextStyle {
            fg: color.map(String::from),
            bg: bg.map(String::from),
            ..TextStyle::default()
        };
        match bold {
            Some(true) => style.add = Modifier::BOLD,
            Some(false) => style.sub = Modifier::BOLD,
            None => {}
        }
        style
    }

    /// `other` on top of this style, like ratatui's `Style::patch`
    pub fn patch(&self, other: &TextStyle) -> TextStyle {
        TextStyle {
            fg: other.fg.clone().or_else(|| self.fg.clone()),
            bg: other.bg.clone().or_else(|| self.bg.clone()),
            add: (self.add - other.sub) | other.add,
            sub: (self.sub - other.add) | other.sub,
        }
    }

    /// The style to draw with, colours looked up in `theme`
    pub fn resolve(&self, theme: &Theme) -> Style {
        let mut style = Style::new()
            .add_modifier(self.add)
            .remove_modifier(self.sub);
        if let Some(fg) = self.fg.as_deref().and_then(|c| theme.resolve(c)) {
            style = style.fg(fg);
        }
        if let Some(bg) = self.bg.as_deref().and_then(|c| theme.resolve(c)) {
            style = style.bg(bg);
        }
        style
    }
}

/// A run of text in one style
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub style: TextStyle,
}

/// Styled text, theme-independent until drawn
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Markup {
    pub pieces: Vec<Piece>,
}

impl Markup {
    /// Text with no markup read in it
    pub fn plain(text: impl Into<String>) -> Self {
        let mut markup = Markup::default();
        markup.push(text, TextStyle::default());
        markup
    }

    /// Reads the markup in `text`, skipping anything wrong with it (see
    /// `problems`, used when the config is checked)
    pub fn parse(text: &str) -> Self {
        parse(text).0
    }

    /// What's wrong with the markup in `text`, one message each
    pub fn problems(text: &str) -> Vec<String> {
        parse(text).1
    }

    /// Adds text in a style, joining it to the last piece when they match
    pub fn push(&mut self, text: impl Into<String>, style: TextStyle) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        match self.pieces.last_mut() {
            Some(last) if last.style == style => last.text.push_str(&text),
            _ => self.pieces.push(Piece { text, style }),
        }
    }

    /// Adds every piece of `other`
    pub fn append(&mut self, other: Markup) {
        for piece in other.pieces {
            self.push(piece.text, piece.style);
        }
    }

    /// Every piece drawn over `base`: the pieces' own styles win
    pub fn over(mut self, base: &TextStyle) -> Self {
        for piece in &mut self.pieces {
            piece.style = base.patch(&piece.style);
        }
        self
    }

    /// `style` added on top of every piece
    pub fn stylize(mut self, style: &TextStyle) -> Self {
        for piece in &mut self.pieces {
            piece.style = piece.style.patch(style);
        }
        self
    }

    /// The text without styles
    pub fn text(&self) -> String {
        self.pieces.iter().map(|p| p.text.as_str()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.iter().all(|p| p.text.is_empty())
    }

    /// The spans to draw, colours looked up in `theme`
    pub fn spans(&self, theme: &Theme) -> Vec<Span<'static>> {
        self.pieces
            .iter()
            .map(|p| Span::styled(p.text.clone(), p.style.resolve(theme)))
            .collect()
    }

    pub fn line(&self, theme: &Theme) -> Line<'static> {
        Line::from(self.spans(theme))
    }

    /// Fills the `{name}` placeholders: each piece's text is split around
    /// them, and `value(name)` (drawn over the piece's style) replaces each
    /// one it knows. Unknown names stay as written.
    pub fn fill(&self, value: impl Fn(&str) -> Option<Markup>) -> Markup {
        let mut result = Markup::default();
        for piece in &self.pieces {
            let mut rest = piece.text.as_str();
            while let Some((before, name, after)) = next_placeholder(rest) {
                match value(name) {
                    Some(filled) => {
                        result.push(before, piece.style.clone());
                        result.append(filled.over(&piece.style));
                    }
                    None => {
                        let written = &rest[..rest.len() - after.len()];
                        result.push(written, piece.style.clone());
                    }
                }
                rest = after;
            }
            result.push(rest, piece.style.clone());
        }
        result
    }

    /// `fill` for text where `{{` and `}}` write literal braces (the
    /// dashboard's lines, whose ASCII art may need braces)
    pub fn fill_escaped(&self, value: impl Fn(&str) -> Option<Markup>) -> Markup {
        let mut result = Markup::default();
        for piece in &self.pieces {
            for token in template_tokens(&piece.text) {
                match token {
                    Token::Text(text) => result.push(text, piece.style.clone()),
                    Token::Name(name) => match value(name) {
                        Some(filled) => result.append(filled.over(&piece.style)),
                        None => result.push(format!("{{{name}}}"), piece.style.clone()),
                    },
                }
            }
        }
        result
    }

    /// The text split at each newline, styles kept: one `Markup` per line
    pub fn lines(&self) -> Vec<Markup> {
        let mut lines = vec![Markup::default()];
        for piece in &self.pieces {
            for (i, part) in piece.text.split('\n').enumerate() {
                if i > 0 {
                    lines.push(Markup::default());
                }
                let line = lines.last_mut().expect("never empty");
                line.push(part, piece.style.clone());
            }
        }
        lines
    }
}

/// A piece of a template with escaped braces
#[derive(Debug, PartialEq, Eq)]
enum Token<'a> {
    Text(&'a str),
    /// `{name}`
    Name(&'a str),
}

/// Splits `text` into literal text and `{name}` placeholders, `{{` and `}}`
/// being literal braces
fn template_tokens(text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let bytes = text.as_bytes();
    // braces are ASCII, so slicing at one is always on a char boundary
    while i < bytes.len() {
        if !matches!(bytes[i], b'{' | b'}') {
            i += 1;
            continue;
        }
        if bytes.get(i + 1) == Some(&bytes[i]) {
            tokens.push(Token::Text(&text[start..i + 1]));
            i += 2;
            start = i;
            continue;
        }
        if bytes[i] == b'{' {
            let inner = &text[i + 1..];
            let end = inner
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(inner.len());
            if end > 0 && inner[end..].starts_with('}') {
                tokens.push(Token::Text(&text[start..i]));
                tokens.push(Token::Name(&inner[..end]));
                i += end + 2;
                start = i;
                continue;
            }
        }
        i += 1;
    }
    tokens.push(Token::Text(&text[start..]));
    tokens.retain(|t| *t != Token::Text(""));
    tokens
}

/// The `{name}` placeholders in a line where `{{` and `}}` are literal braces
pub fn escaped_placeholders(text: &str) -> Vec<&str> {
    template_tokens(text)
        .into_iter()
        .filter_map(|t| match t {
            Token::Name(name) => Some(name),
            Token::Text(_) => None,
        })
        .collect()
}

/// The first `{name}` in `text`: what's before it, the name, what's after
fn next_placeholder(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    while let Some(start) = text[from..].find('{').map(|i| i + from) {
        let inner = &text[start + 1..];
        let end = inner
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(inner.len());
        if inner[end..].starts_with('}') {
            return Some((&text[..start], &inner[..end], &inner[end + 1..]));
        }
        from = start + 1;
    }
    None
}

const ATTRIBUTES: &[(&str, Modifier)] = &[
    ("bold", Modifier::BOLD),
    ("b", Modifier::BOLD),
    ("italic", Modifier::ITALIC),
    ("i", Modifier::ITALIC),
    ("underline", Modifier::UNDERLINED),
    ("u", Modifier::UNDERLINED),
    ("strike", Modifier::CROSSED_OUT),
    ("s", Modifier::CROSSED_OUT),
    ("dim", Modifier::DIM),
    ("d", Modifier::DIM),
    ("reverse", Modifier::REVERSED),
    ("r", Modifier::REVERSED),
];

fn attribute(word: &str) -> Option<Modifier> {
    ATTRIBUTES
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, m)| *m)
}

/// A theme colour name, `#RRGGBB` or `#RGB`
pub fn is_color(word: &str) -> bool {
    COLOR_NAMES.contains(&word) || parse_hex(word).is_some()
}

/// Every word a tag can hold, for suggestions
fn style_words() -> Vec<&'static str> {
    let mut words: Vec<&str> = COLOR_NAMES.to_vec();
    words.extend(ATTRIBUTES.iter().map(|(name, _)| *name));
    words.extend(["on", "not"]);
    words
}

/// The style a tag's text names, and what's wrong with it (bad words are
/// skipped)
fn tag_style(tag: &str) -> (TextStyle, Vec<String>) {
    let mut style = TextStyle::default();
    let mut problems = Vec::new();
    let mut words = tag.split_whitespace();
    while let Some(word) = words.next() {
        let word = word.to_lowercase();
        let word = word.as_str();
        match word {
            "on" | "not" => {
                let Some(next) = words.next() else {
                    problems.push(format!("'[{tag}]': '{word}' needs a word after it"));
                    continue;
                };
                let next = next.to_lowercase();
                match (word, attribute(&next)) {
                    ("on", _) if is_color(&next) => style.bg = Some(next),
                    ("not", Some(modifier)) => {
                        style.add.remove(modifier);
                        style.sub |= modifier;
                    }
                    _ => problems.push(unknown(tag, &next)),
                }
            }
            _ if is_color(word) => style.fg = Some(word.to_string()),
            _ => match attribute(word) {
                Some(modifier) => style = style.with(modifier),
                None => problems.push(unknown(tag, word)),
            },
        }
    }
    (style, problems)
}

fn unknown(tag: &str, word: &str) -> String {
    let mut message = format!("'[{tag}]': unknown color or style '{word}'");
    if !word.starts_with('#')
        && let Some(close) = closest(word, style_words())
    {
        message.push_str(&format!(", did you mean '{close}'?"));
    } else if word.starts_with('#') {
        message.push_str(", colors look like '#88C0D0'");
    }
    message
}

/// The next tag at or after `from`: where its backslashes start, where the
/// `[` is, its text and the index just past `]`
fn next_tag(text: &str, from: usize) -> Option<(usize, usize, &str, usize)> {
    let mut search = from;
    while let Some(open) = text[search..].find('[').map(|i| i + search) {
        let rest = &text[open + 1..];
        let starts_like_a_tag = rest
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '#' || c == '/' || c == '@');
        let close = rest.find(']');
        let reopen = rest.find('[');
        if let (true, Some(close)) = (starts_like_a_tag, close)
            && reopen.is_none_or(|r| r > close)
        {
            let slashes = text[from..open].len() - text[from..open].trim_end_matches('\\').len();
            return Some((open - slashes, open, &rest[..close], open + 1 + close + 1));
        }
        search = open + 1;
    }
    None
}

/// Reads markup, like Rich's `render`, collecting problems instead of failing
fn parse(text: &str) -> (Markup, Vec<String>) {
    let mut markup = Markup::default();
    let mut problems = Vec::new();
    // open tags, innermost last: (written text, style)
    let mut stack: Vec<(String, TextStyle)> = Vec::new();
    let current = |stack: &[(String, TextStyle)]| {
        stack
            .iter()
            .fold(TextStyle::default(), |style, (_, s)| style.patch(s))
    };

    let mut position = 0;
    while let Some((slashes_at, open, tag, end)) = next_tag(text, position) {
        markup.push(&text[position..slashes_at], current(&stack));
        let slashes = open - slashes_at;
        markup.push("\\".repeat(slashes / 2), current(&stack));
        position = end;
        if slashes % 2 == 1 {
            // an escaped tag is plain text
            markup.push(&text[open..end], current(&stack));
            continue;
        }

        if let Some(closing) = tag.strip_prefix('/') {
            let closing = closing.trim();
            let found = if closing.is_empty() {
                stack.len().checked_sub(1)
            } else {
                stack.iter().rposition(|(written, _)| written == closing)
            };
            match found {
                Some(index) => {
                    stack.remove(index);
                }
                None if closing.is_empty() => {
                    problems.push("'[/]' has no open tag to close".to_string())
                }
                None => problems.push(format!("'[/{closing}]' doesn't close any open tag")),
            }
            continue;
        }

        let (style, mut wrong) = tag_style(tag);
        problems.append(&mut wrong);
        stack.push((tag.trim().to_string(), style));
    }
    markup.push(&text[position..], current(&stack));
    (markup, problems)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    fn pieces(markup: &Markup) -> Vec<(&str, Option<&str>, Option<&str>, Modifier)> {
        markup
            .pieces
            .iter()
            .map(|p| {
                (
                    p.text.as_str(),
                    p.style.fg.as_deref(),
                    p.style.bg.as_deref(),
                    p.style.add,
                )
            })
            .collect()
    }

    #[test]
    fn plain_text_stays_as_written() {
        let markup = Markup::parse("Buy milk");
        assert_eq!(
            pieces(&markup),
            [("Buy milk", None, None, Modifier::empty())]
        );
        assert!(Markup::problems("Buy milk").is_empty());
    }

    #[test]
    fn tags_colour_their_text() {
        let markup = Markup::parse("a [green]b[/] c");
        assert_eq!(
            pieces(&markup),
            [
                ("a ", None, None, Modifier::empty()),
                ("b", Some("green"), None, Modifier::empty()),
                (" c", None, None, Modifier::empty()),
            ]
        );
    }

    #[test]
    fn tags_nest_and_combine() {
        let markup = Markup::parse("[bold primary]a [on #112233 italic]b[/] c[/]d");
        assert_eq!(
            pieces(&markup),
            [
                ("a ", Some("primary"), None, Modifier::BOLD),
                (
                    "b",
                    Some("primary"),
                    Some("#112233"),
                    Modifier::BOLD | Modifier::ITALIC
                ),
                (" c", Some("primary"), None, Modifier::BOLD),
                ("d", None, None, Modifier::empty()),
            ]
        );
    }

    #[test]
    fn every_attribute_and_its_short_name() {
        for (word, modifier) in ATTRIBUTES {
            let markup = Markup::parse(&format!("[{word}]x"));
            assert_eq!(markup.pieces[0].style.add, *modifier, "{word}");
        }
        let markup = Markup::parse("[bold]a[not bold]b");
        assert_eq!(markup.pieces[1].style.add, Modifier::empty());
        assert_eq!(markup.pieces[1].style.sub, Modifier::BOLD);
    }

    #[test]
    fn a_named_closing_tag_closes_that_tag() {
        let markup = Markup::parse("[red]a[bold]b[/red]c[/]d");
        assert_eq!(
            pieces(&markup),
            [
                ("a", Some("red"), None, Modifier::empty()),
                ("b", Some("red"), None, Modifier::BOLD),
                ("c", None, None, Modifier::BOLD),
                ("d", None, None, Modifier::empty()),
            ]
        );
    }

    #[test]
    fn brackets_that_arent_tags_are_text() {
        for text in ["[1/2]", "[Note] x", "a [ b ]", "[]", "x[", "[x [y]"] {
            let markup = Markup::parse(text);
            assert_eq!(markup.text(), text.replace("[y]", ""), "{text}");
        }
        assert_eq!(Markup::parse("[1/2]").text(), "[1/2]");
    }

    #[test]
    fn a_backslash_escapes_a_tag() {
        assert_eq!(Markup::parse(r"\[green]x").text(), "[green]x");
        assert!(Markup::parse(r"\[green]x").pieces[0].style.fg.is_none());
        // two backslashes are one literal backslash, then a real tag
        let markup = Markup::parse(r"\\[green]x");
        assert_eq!(markup.text(), r"\x");
        assert_eq!(markup.pieces[1].style.fg.as_deref(), Some("green"));
        // only before a tag
        assert_eq!(Markup::parse(r"a\b \[1]").text(), r"a\b \[1]");
    }

    #[test]
    fn mistakes_are_reported_and_skipped() {
        assert_eq!(
            Markup::problems("[gren]x[/]"),
            ["'[gren]': unknown color or style 'gren', did you mean 'green'?"]
        );
        let markup = Markup::parse("[gren bold]x");
        assert_eq!(pieces(&markup), [("x", None, None, Modifier::BOLD)]);
        assert_eq!(Markup::problems("x[/]"), ["'[/]' has no open tag to close"]);
        assert_eq!(
            Markup::problems("[red]x[/blue]"),
            ["'[/blue]' doesn't close any open tag"]
        );
        assert_eq!(
            Markup::problems("[on]x"),
            ["'[on]': 'on' needs a word after it"]
        );
        assert_eq!(
            Markup::problems("[#12345]x"),
            ["'[#12345]': unknown color or style '#12345', colors look like '#88C0D0'"]
        );
        // an unclosed tag runs to the end, as in Rich
        assert!(Markup::problems("[red]x").is_empty());
    }

    #[test]
    fn colours_resolve_against_the_theme() {
        let theme = Theme::nord();
        let line = Markup::parse("[primary on red]x[/][#010203]y").line(&theme);
        assert_eq!(line.spans[0].style.fg, Some(theme.primary));
        assert_eq!(line.spans[0].style.bg, Some(theme.red));
        assert_eq!(line.spans[1].style.fg, Some(Color::Rgb(1, 2, 3)));
    }

    #[test]
    fn placeholders_are_filled_with_literal_text_over_the_tag_style() {
        let template = Markup::parse("{description}[green] {done}/{total}[/] {nope}");
        let filled = template.fill(|name| match name {
            "description" => Some(Markup::plain("[red]x[/]")),
            "done" => Some(Markup::plain("1")),
            "total" => Some(Markup::plain("2")),
            _ => None,
        });
        assert_eq!(
            pieces(&filled),
            [
                ("[red]x[/]", None, None, Modifier::empty()),
                (" 1/2", Some("green"), None, Modifier::empty()),
                (" {nope}", None, None, Modifier::empty()),
            ]
        );
    }

    #[test]
    fn a_filled_value_keeps_its_own_style_over_the_template() {
        let template = Markup::parse("[bold green]<{}>[/]");
        let value = Markup::plain("a").stylize(&TextStyle::fg("red"));
        let filled = template.fill(|_| Some(value.clone()));
        assert_eq!(
            pieces(&filled),
            [
                ("<", Some("green"), None, Modifier::BOLD),
                ("a", Some("red"), None, Modifier::BOLD),
                (">", Some("green"), None, Modifier::BOLD),
            ]
        );
    }

    #[test]
    fn escaped_braces_are_literal_when_filling() {
        let template = Markup::parse("{{x}} [red]{n}[/] {nope} {{{n}}} }} {");
        let filled = template.fill_escaped(|name| (name == "n").then(|| Markup::plain("3")));
        assert_eq!(filled.text(), "{x} 3 {nope} {3} } {");
        assert_eq!(filled.pieces[1].style.fg.as_deref(), Some("red"));
        assert_eq!(
            escaped_placeholders("{{x}} {a} é{b}{} {{{c}}}"),
            ["a", "b", "c"]
        );
    }

    #[test]
    fn lines_split_at_newlines_keeping_styles() {
        let markup = Markup::parse("a\n[red]b\nc[/]\n");
        let lines = markup.lines();
        let texts: Vec<String> = lines.iter().map(Markup::text).collect();
        assert_eq!(texts, ["a", "b", "c", ""]);
        assert_eq!(lines[2].pieces[0].style.fg.as_deref(), Some("red"));
    }

    #[test]
    fn patching_follows_ratatui() {
        let base = TextStyle::fg("red").with(Modifier::BOLD);
        let over = TextStyle::from_settings(None, Some("blue"), Some(false));
        let patched = base.patch(&over);
        assert_eq!(patched.fg.as_deref(), Some("red"));
        assert_eq!(patched.bg.as_deref(), Some("blue"));
        assert_eq!(patched.add, Modifier::empty());
        assert_eq!(patched.sub, Modifier::BOLD);
    }
}

//! Styled text from Lua: what widgets, formatters and the dashboard return
//!
//! A plain Lua string is always literal text, never markup, so data put in it
//! (a description, a command's output) can't turn into colours by accident.
//! Colour comes from a `Styled` value, which wraps `Markup` (colours stay
//! theme *names* until drawn, so `set_theme` recolours them):
//!
//! - `dooit.styled(text, {color = "green", bold = true})`: one style over
//!   `text` (a string, a styled value or a list of pieces); styles already in
//!   `text` win over it, like nested markup tags.
//! - `dooit.markup("[green]done[/]")`: the same markup as `config.toml`.
//! - `a .. b` joins styled values and strings into a styled value; a list of
//!   pieces (`{"due ", dooit.styled(...)}`) is joined the same way wherever
//!   text is expected.

use mlua::{AnyUserData, Lua, MetaMethod, UserData, UserDataMethods, Value};
use ratatui::style::Modifier;
use serde::Deserialize;

use super::{from_lua, raise};
use crate::config::values::Color;
use crate::markup::{Markup, TextStyle};

/// A styled text value in Lua
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styled(pub Markup);

impl UserData for Styled {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // either side may be the string, so both operands come as values
        methods.add_meta_function(MetaMethod::Concat, |lua, (a, b): (Value, Value)| {
            let mut joined = piece(lua, a)?;
            joined.append(piece(lua, b)?);
            Ok(Styled(joined))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.0.text()));
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| {
            Ok(unicode_width::UnicodeWidthStr::width(
                this.0.text().as_str(),
            ))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<Styled>().is_ok_and(|o| *o == *this))
        });
    }
}

/// What a value is when text is expected: `None` for `nil`
///
/// Strings and numbers are literal text, styled values keep their styles,
/// and a list is its pieces joined (nested lists too).
pub fn to_markup(value: Value) -> Result<Option<Markup>, String> {
    match value {
        Value::Nil => Ok(None),
        Value::String(text) => Ok(Some(Markup::plain(text.to_string_lossy()))),
        Value::Integer(n) => Ok(Some(Markup::plain(n.to_string()))),
        Value::Number(n) => Ok(Some(Markup::plain(number_text(n)))),
        Value::UserData(data) => match data.borrow::<Styled>() {
            Ok(styled) => Ok(Some(styled.0.clone())),
            Err(_) => Err(expected("userdata")),
        },
        Value::Table(table) => {
            let mut joined = Markup::default();
            for item in table.sequence_values::<Value>() {
                let item = item.map_err(|e| super::error_message(&e))?;
                match to_markup(item)? {
                    Some(markup) => joined.append(markup),
                    None => return Err(expected("nil")),
                }
            }
            Ok(Some(joined))
        }
        other => Err(expected(other.type_name())),
    }
}

fn expected(got: &str) -> String {
    format!("expected text, styled text or a list of them, got {got}")
}

/// A number as Lua's `tostring` writes it (`3`, `2.5`)
fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.is_finite() && n.abs() < 1e15 {
        format!("{n:.1}")
    } else {
        n.to_string()
    }
}

/// One side of `..`, or a piece of `dooit.styled`'s text: never `nil`
fn piece(lua: &Lua, value: Value) -> mlua::Result<Markup> {
    match to_markup(value) {
        Ok(Some(markup)) => Ok(markup),
        Ok(None) => Err(raise(lua, expected("nil"))),
        Err(message) => Err(raise(lua, message)),
    }
}

/// `dooit.styled(text, style)`
pub fn styled(lua: &Lua, (text, style): (Value, Value)) -> mlua::Result<Styled> {
    let markup = piece(lua, text)?;
    Ok(Styled(markup.over(&text_style(from_lua(lua, style)?))))
}

/// `dooit.markup(text)`: colour markup as `config.toml` reads it; a mistake
/// in it is an error
pub fn markup(lua: &Lua, text: String) -> mlua::Result<Styled> {
    if let Some(problem) = Markup::problems(&text).into_iter().next() {
        return Err(raise(lua, problem));
    }
    Ok(Styled(Markup::parse(&text)))
}

/// `dooit.styled`'s style: `false` turns an attribute off (over a style
/// that has it)
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Style {
    color: Option<Color>,
    bg: Option<Color>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    dim: Option<bool>,
    reverse: Option<bool>,
}

fn text_style(s: Style) -> TextStyle {
    let mut style = TextStyle {
        fg: s.color.map(|c| c.0),
        bg: s.bg.map(|c| c.0),
        ..TextStyle::default()
    };
    let attributes = [
        (s.bold, Modifier::BOLD),
        (s.italic, Modifier::ITALIC),
        (s.underline, Modifier::UNDERLINED),
        (s.strike, Modifier::CROSSED_OUT),
        (s.dim, Modifier::DIM),
        (s.reverse, Modifier::REVERSED),
    ];
    for (on, modifier) in attributes {
        match on {
            Some(true) => style = style.with(modifier),
            Some(false) => {
                style.add.remove(modifier);
                style.sub |= modifier;
            }
            None => {}
        }
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua() -> Lua {
        let lua = Lua::new();
        let dooit = lua.create_table().unwrap();
        dooit
            .set("styled", lua.create_function(styled).unwrap())
            .unwrap();
        dooit
            .set("markup", lua.create_function(markup).unwrap())
            .unwrap();
        lua.globals().set("dooit", dooit).unwrap();
        lua
    }

    fn markup_of(code: &str) -> Result<Option<Markup>, String> {
        let lua = lua();
        let value = lua
            .load(code)
            .set_name("=test")
            .eval::<Value>()
            .map_err(|e| super::super::error_message(&e))?;
        to_markup(value)
    }

    fn pieces(markup: &Markup) -> Vec<(String, Option<String>, Option<String>, Modifier)> {
        markup
            .pieces
            .iter()
            .map(|p| {
                (
                    p.text.clone(),
                    p.style.fg.clone(),
                    p.style.bg.clone(),
                    p.style.add,
                )
            })
            .collect()
    }

    #[test]
    fn strings_are_literal() {
        let markup = markup_of("return '[red]x[/]'").unwrap().unwrap();
        assert_eq!(markup, Markup::plain("[red]x[/]"));
        assert_eq!(markup_of("return 3").unwrap(), Some(Markup::plain("3")));
        assert_eq!(markup_of("return 2.5").unwrap(), Some(Markup::plain("2.5")));
        assert_eq!(markup_of("return 2.0").unwrap(), Some(Markup::plain("2.0")));
        assert_eq!(markup_of("return nil").unwrap(), None);
    }

    #[test]
    fn styled_values_keep_their_style_through_concatenation() {
        let markup = markup_of(
            "return 'due ' .. dooit.styled('today', {color = 'red', bold = true}) .. '!'",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            pieces(&markup),
            [
                ("due ".into(), None, None, Modifier::empty()),
                ("today".into(), Some("red".into()), None, Modifier::BOLD),
                ("!".into(), None, None, Modifier::empty()),
            ]
        );
    }

    #[test]
    fn lists_join_their_pieces() {
        let markup = markup_of("return {'a', {dooit.markup('[green]b[/]'), 1}}")
            .unwrap()
            .unwrap();
        assert_eq!(
            pieces(&markup),
            [
                ("a".into(), None, None, Modifier::empty()),
                ("b".into(), Some("green".into()), None, Modifier::empty()),
                ("1".into(), None, None, Modifier::empty()),
            ]
        );
    }

    #[test]
    fn an_outer_style_goes_under_the_inner_ones() {
        let markup = markup_of(
            "return dooit.styled({'a', dooit.styled('b', {color = 'red'})}, \
             {color = 'blue', bg = '#112233', italic = true})",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            pieces(&markup),
            [
                (
                    "a".into(),
                    Some("blue".into()),
                    Some("#112233".into()),
                    Modifier::ITALIC
                ),
                (
                    "b".into(),
                    Some("red".into()),
                    Some("#112233".into()),
                    Modifier::ITALIC
                ),
            ]
        );
    }

    #[test]
    fn mistakes_are_errors_with_suggestions() {
        let error = |code| markup_of(code).unwrap_err();
        assert_eq!(
            error("return dooit.styled('x', {color = 'gren'})"),
            "test:1: color: expected a theme color name or a color like '#88C0D0', got 'gren'"
        );
        assert_eq!(
            error("return dooit.styled('x', {bolt = true})"),
            "test:1: unknown field `bolt`, expected one of `color`, `bg`, `bold`, `italic`, \
             `underline`, `strike`, `dim`, `reverse`"
        );
        assert_eq!(
            error("return dooit.styled('x', {bold = 1})"),
            "test:1: bold: invalid type: integer `1`, expected a boolean"
        );
        assert_eq!(
            error("return dooit.markup('[gren]x')"),
            "test:1: '[gren]': unknown color or style 'gren', did you mean 'green'?"
        );
        assert_eq!(
            error("return true"),
            "expected text, styled text or a list of them, got boolean"
        );
    }

    #[test]
    fn tostring_and_length_read_the_text() {
        let lua = lua();
        let text: String = lua
            .load("return tostring(dooit.markup('[red]ab[/]') .. 'c')")
            .eval()
            .unwrap();
        assert_eq!(text, "abc");
        let width: i64 = lua.load("return #dooit.styled('日本', {})").eval().unwrap();
        assert_eq!(width, 4);
    }
}

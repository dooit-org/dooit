//! `[appearance]`: pane borders and the fading of the unfocused pane
//!
//! These replace the Textual CSS the Python version let users write (and
//! dooit-extras' `dim_unfocused` and `custom_tree_borders` scripts).

use ratatui::symbols::border;
use ratatui::widgets::BorderType;
use serde::de::Error;
use serde::{Deserialize, Deserializer};
use strum::VariantNames;

/// How a pane's border is drawn; `heavy` is `thick` and `hidden` is `none`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, VariantNames)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum BorderKind {
    /// `┌─┐`
    Plain,
    /// `╭─╮`
    Rounded,
    /// `╔═╗`
    Double,
    /// `┏━┓`, the default (Textual's "heavy")
    #[serde(alias = "heavy")]
    Thick,
    /// `┏╍┓`, Textual's "dashed"
    Dashed,
    /// `▗▄▖`, Textual's "inner"
    QuadrantInside,
    /// `▛▀▜`, Textual's "outer"
    QuadrantOutside,
    /// Blank: the border's space and the title stay, as in Textual
    Blank,
    /// No border at all: the pane's content takes its space, and there's no
    /// title (Textual's "none" and "hidden")
    #[serde(alias = "hidden")]
    None,
}

impl BorderKind {
    /// The characters to draw it with; `None` for no border
    pub fn set(self) -> Option<border::Set<'static>> {
        let kind = match self {
            BorderKind::Plain => BorderType::Plain,
            BorderKind::Rounded => BorderType::Rounded,
            BorderKind::Double => BorderType::Double,
            BorderKind::Thick => BorderType::Thick,
            BorderKind::Dashed => BorderType::HeavyDoubleDashed,
            BorderKind::QuadrantInside => BorderType::QuadrantInside,
            BorderKind::QuadrantOutside => BorderType::QuadrantOutside,
            BorderKind::Blank => return Some(border::EMPTY),
            BorderKind::None => return None,
        };
        Some(BorderType::border_symbols(kind))
    }
}

/// The `[appearance]` settings
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    /// 1–100: how much of the unfocused tree pane shows over the background
    /// (100: no fading)
    #[serde(deserialize_with = "opacity")]
    pub unfocused_opacity: u8,
    /// The border of unfocused panes and of the dashboard
    pub border: BorderKind,
    /// The border of the focused pane
    pub focused_border: BorderKind,
}

fn opacity<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    match u8::deserialize(deserializer)? {
        n @ 1..=100 => Ok(n),
        n => Err(D::Error::custom(format!(
            "expected a number from 1 to 100, got {n}"
        ))),
    }
}

impl Appearance {
    /// The border a pane gets
    pub fn border(&self, focused: bool) -> BorderKind {
        if focused {
            self.focused_border
        } else {
            self.border
        }
    }

    /// How opaque a tree pane is drawn, 0.0–1.0
    pub fn opacity(&self, focused: bool) -> f32 {
        if focused {
            1.0
        } else {
            f32::from(self.unfocused_opacity.clamp(1, 100)) / 100.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borders_draw_with_their_characters() {
        assert_eq!(BorderKind::Thick.set().unwrap().top_left, "┏");
        assert_eq!(BorderKind::Dashed.set().unwrap().horizontal_top, "╍");
        assert_eq!(BorderKind::Blank.set().unwrap().top_left, " ");
        assert!(BorderKind::None.set().is_none());
    }

    #[test]
    fn only_the_unfocused_pane_fades() {
        let appearance = Appearance {
            unfocused_opacity: 60,
            ..crate::config::defaults().appearance
        };
        assert_eq!(appearance.opacity(true), 1.0);
        assert_eq!(appearance.opacity(false), 0.6);
        assert_eq!(crate::config::defaults().appearance.opacity(false), 1.0);
    }
}

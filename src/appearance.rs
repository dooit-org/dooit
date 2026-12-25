//! `[appearance]`: pane borders and the fading of the unfocused pane
//!
//! These replace the Textual CSS the Python version let users write (and
//! dooit-extras' `dim_unfocused` and `custom_tree_borders` scripts).

use ratatui::symbols::border;
use ratatui::widgets::BorderType;

/// How a pane's border is drawn
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderKind {
    /// `┌─┐`
    Plain,
    /// `╭─╮`
    Rounded,
    /// `╔═╗`
    Double,
    /// `┏━┓`, the default (Textual's "heavy")
    #[default]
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
    None,
}

impl BorderKind {
    /// Every name `border`/`focused_border` take; `heavy` is `thick` and
    /// `hidden` is `none`
    pub const NAMES: [&str; 11] = [
        "plain",
        "rounded",
        "double",
        "thick",
        "heavy",
        "dashed",
        "quadrant_inside",
        "quadrant_outside",
        "blank",
        "hidden",
        "none",
    ];

    pub fn from_name(name: &str) -> Option<BorderKind> {
        Some(match name {
            "plain" => BorderKind::Plain,
            "rounded" => BorderKind::Rounded,
            "double" => BorderKind::Double,
            "thick" | "heavy" => BorderKind::Thick,
            "dashed" => BorderKind::Dashed,
            "quadrant_inside" => BorderKind::QuadrantInside,
            "quadrant_outside" => BorderKind::QuadrantOutside,
            "blank" => BorderKind::Blank,
            "none" | "hidden" => BorderKind::None,
            _ => return None,
        })
    }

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    /// 1–100: how much of the unfocused tree pane shows over the background
    /// (100: no fading)
    pub unfocused_opacity: u8,
    /// The border of unfocused panes and of the dashboard
    pub border: BorderKind,
    /// The border of the focused pane
    pub focused_border: BorderKind,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            unfocused_opacity: 100,
            border: BorderKind::Thick,
            focused_border: BorderKind::Thick,
        }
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
    fn every_name_has_a_kind() {
        for name in BorderKind::NAMES {
            assert!(BorderKind::from_name(name).is_some(), "{name}");
        }
        assert_eq!(BorderKind::from_name("heavy"), Some(BorderKind::Thick));
        assert_eq!(BorderKind::from_name("round"), None);
        assert_eq!(BorderKind::Thick.set().unwrap().top_left, "┏");
        assert_eq!(BorderKind::Dashed.set().unwrap().horizontal_top, "╍");
        assert_eq!(BorderKind::Blank.set().unwrap().top_left, " ");
        assert_eq!(BorderKind::from_name("hidden"), Some(BorderKind::None));
        assert!(BorderKind::None.set().is_none());
    }

    #[test]
    fn only_the_unfocused_pane_fades() {
        let appearance = Appearance {
            unfocused_opacity: 60,
            ..Appearance::default()
        };
        assert_eq!(appearance.opacity(true), 1.0);
        assert_eq!(appearance.opacity(false), 0.6);
        assert_eq!(Appearance::default().opacity(false), 1.0);
    }
}

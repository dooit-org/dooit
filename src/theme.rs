//! Theme colours

use ratatui::style::Color;

/// Every colour name a theme defines, in the order users see them
pub const COLOR_NAMES: [&str; 16] = [
    "background1",
    "background2",
    "background3",
    "foreground1",
    "foreground2",
    "foreground3",
    "red",
    "orange",
    "yellow",
    "green",
    "blue",
    "purple",
    "magenta",
    "cyan",
    "primary",
    "secondary",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub background1: Color,
    pub background2: Color,
    pub background3: Color,
    pub foreground1: Color,
    pub foreground2: Color,
    pub foreground3: Color,
    pub red: Color,
    pub orange: Color,
    pub yellow: Color,
    pub green: Color,
    pub blue: Color,
    pub purple: Color,
    pub magenta: Color,
    pub cyan: Color,
    pub primary: Color,
    pub secondary: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Theme::nord()
    }
}

impl Theme {
    pub fn nord() -> Self {
        let cyan = hex("#8FBCBB");
        let blue = hex("#81A1C1");
        Theme {
            name: "dooit-nord".into(),
            background1: hex("#2E3440"),
            background2: hex("#3B4252"),
            background3: hex("#434C5E"),
            foreground1: hex("#D8DEE9"),
            foreground2: hex("#E5E9F0"),
            foreground3: hex("#ECEFF4"),
            red: hex("#BF616A"),
            orange: hex("#D08770"),
            yellow: hex("#EBCB8B"),
            green: hex("#A3BE8C"),
            blue,
            purple: hex("#B48EAD"),
            magenta: hex("#B48EAD"),
            cyan,
            primary: cyan,
            secondary: blue,
        }
    }

    /// Looks a colour up by its name (`"primary"`, `"red"`, ...)
    pub fn get(&self, name: &str) -> Option<Color> {
        Some(match name {
            "background1" => self.background1,
            "background2" => self.background2,
            "background3" => self.background3,
            "foreground1" => self.foreground1,
            "foreground2" => self.foreground2,
            "foreground3" => self.foreground3,
            "red" => self.red,
            "orange" => self.orange,
            "yellow" => self.yellow,
            "green" => self.green,
            "blue" => self.blue,
            "purple" => self.purple,
            "magenta" => self.magenta,
            "cyan" => self.cyan,
            "primary" => self.primary,
            "secondary" => self.secondary,
            _ => return None,
        })
    }

    /// Sets a colour by name; returns false for an unknown name
    pub fn set(&mut self, name: &str, color: Color) -> bool {
        let slot = match name {
            "background1" => &mut self.background1,
            "background2" => &mut self.background2,
            "background3" => &mut self.background3,
            "foreground1" => &mut self.foreground1,
            "foreground2" => &mut self.foreground2,
            "foreground3" => &mut self.foreground3,
            "red" => &mut self.red,
            "orange" => &mut self.orange,
            "yellow" => &mut self.yellow,
            "green" => &mut self.green,
            "blue" => &mut self.blue,
            "purple" => &mut self.purple,
            "magenta" => &mut self.magenta,
            "cyan" => &mut self.cyan,
            "primary" => &mut self.primary,
            "secondary" => &mut self.secondary,
            _ => return false,
        };
        *slot = color;
        true
    }
}

/// Parses `#RRGGBB` or `#RGB`
pub fn parse_hex(value: &str) -> Option<Color> {
    let digits = value.strip_prefix('#')?;
    let digits: String = match digits.len() {
        6 => digits.to_string(),
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        _ => return None,
    };
    let n = u32::from_str_radix(&digits, 16).ok()?;
    Some(Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn hex(value: &str) -> Color {
    parse_hex(value).expect("built-in colours are valid")
}

/// How far Textual blends dim text towards the background (its `DIM_FACTOR`)
///
/// Textual draws Rich's `dim` style as the text colour at 66% over
/// `background1` rather than sending the terminal's dim attribute.
pub const DIM_FACTOR: f32 = 0.66;

/// Textual's own default foreground, `#e0e0e0`
///
/// The Python version shows this, whatever the dooit theme, where its CSS sets
/// no colour of its own: the dashboard text and an unfocused pane's highlighted
/// row.
pub const TEXTUAL_FOREGROUND: Color = Color::Rgb(0xE0, 0xE0, 0xE0);

/// Mixes `color` over `background`; `alpha` 1.0 is all `color`
///
/// Textual shows "colour at N%" this way, and dooit uses it for dim text and
/// for the faded unfocused pane.
pub fn blend(color: Color, background: Color, alpha: f32) -> Color {
    match (color, background) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            // Truncated like Textual's `Color.blend`, so colours match exactly
            let mix = |a: u8, b: u8| (b as f64 + (a as f64 - b as f64) * alpha as f64) as u8;
            Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
        }
        _ => color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours_parse_in_both_lengths() {
        assert_eq!(parse_hex("#fff"), Some(Color::Rgb(255, 255, 255)));
        assert_eq!(parse_hex("#2E3440"), Some(Color::Rgb(0x2E, 0x34, 0x40)));
        assert_eq!(parse_hex("2E3440"), None);
        assert_eq!(parse_hex("#12345"), None);
    }

    #[test]
    fn blending_mixes_towards_the_background() {
        let white = Color::Rgb(255, 255, 255);
        let black = Color::Rgb(0, 0, 0);
        assert_eq!(blend(white, black, 0.5), Color::Rgb(127, 127, 127));
        assert_eq!(blend(white, black, 1.0), white);
        assert_eq!(blend(black, white, 0.5), Color::Rgb(127, 127, 127));
        // nord's focused highlight, as Textual draws it
        let theme = Theme::nord();
        assert_eq!(
            blend(theme.secondary, theme.background1, 0.4),
            Color::Rgb(0x4F, 0x5F, 0x73)
        );
        assert_eq!(
            blend(theme.foreground3, theme.background1, DIM_FACTOR),
            Color::Rgb(0xAB, 0xAF, 0xB6)
        );
    }

    #[test]
    fn every_colour_name_resolves() {
        let theme = Theme::nord();
        for name in COLOR_NAMES {
            assert!(theme.get(name).is_some(), "{name}");
        }
        assert_eq!(theme.get("primary"), Some(theme.cyan));
    }
}

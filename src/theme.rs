//! Theme colours and the built-in themes
//!
//! Everything on screen takes its colour from `App::theme`, so switching the
//! theme recolours everything. The only exceptions are Textual's own
//! constants below (`TEXTUAL_FOREGROUND`, `DIM_FACTOR`), which the Python
//! version shows the same whatever the dooit theme.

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

/// The built-in themes (decision I), the default first; a user theme can't
/// take their names
pub const BUILTIN_THEMES: [&str; 7] = [
    "dooit-nord",
    "dooit-gruvbox",
    "dooit-catppuccin",
    "dooit-dracula",
    "dooit-material",
    "dooit-nymph",
    "dooit-everforest",
];

/// One built-in theme: its colours in `COLOR_NAMES` order up to `cyan`, then
/// which of them `primary` and `secondary` are
struct Builtin {
    name: &'static str,
    colors: [&'static str; 14],
    primary: &'static str,
    secondary: &'static str,
}

/// Nord, gruvbox and catppuccin are the Python version's own themes; the
/// rest come from the old dooit-extras package
const BUILTINS: [Builtin; 7] = [
    Builtin {
        name: "dooit-nord",
        colors: [
            "#2E3440", "#3B4252", "#434C5E", "#D8DEE9", "#E5E9F0", "#ECEFF4", "#BF616A", "#D08770",
            "#EBCB8B", "#A3BE8C", "#81A1C1", "#B48EAD", "#B48EAD", "#8FBCBB",
        ],
        primary: "cyan",
        secondary: "blue",
    },
    Builtin {
        name: "dooit-gruvbox",
        colors: [
            "#282828", "#3C3836", "#504945", "#D5C4A1", "#EBDBB2", "#FBF1C7", "#FB4934", "#FE8019",
            "#FABD2F", "#B8BB26", "#83A598", "#D3869B", "#D3869B", "#8EC07C",
        ],
        primary: "yellow",
        secondary: "blue",
    },
    Builtin {
        name: "dooit-catppuccin",
        colors: [
            "#1E1E2E", "#313244", "#45475A", "#A6ADC8", "#BAC2DE", "#CDD6F4", "#F38BA8", "#FAB387",
            "#F9E2AF", "#A6E3A1", "#89B4FA", "#CBA6F7", "#CBA6F7", "#94E2D5",
        ],
        primary: "purple",
        secondary: "blue",
    },
    Builtin {
        name: "dooit-dracula",
        colors: [
            "#282a36", "#44475a", "#5f637e", "#cccccc", "#e6e6e6", "#f8f8f2", "#ff5555", "#ffb86c",
            "#f1fa8c", "#50fa7b", "#8be9fd", "#bd93f9", "#ff79c6", "#8be9fd",
        ],
        primary: "purple",
        secondary: "cyan",
    },
    Builtin {
        name: "dooit-material",
        colors: [
            "#263238", "#2E3C43", "#314549", "#90A4AE", "#B0BEC5", "#EEFFFF", "#F07178", "#F78C6C",
            "#FFCB6B", "#C3E88D", "#82AAFF", "#C792EA", "#FF5370", "#89DDFF",
        ],
        primary: "blue",
        secondary: "cyan",
    },
    Builtin {
        name: "dooit-nymph",
        colors: [
            "#1A2023", "#252B2E", "#373D40", "#5B6265", "#BCC4C9", "#ECEFF4", "#BC7171", "#C99577",
            "#D5BE82", "#9FBC85", "#7C9BB4", "#B48EAD", "#A883A2", "#89B7B0",
        ],
        primary: "cyan",
        secondary: "blue",
    },
    Builtin {
        name: "dooit-everforest",
        colors: [
            "#2b3339", "#323d43", "#3a454a", "#d3c6aa", "#e9e8d2", "#fdf6e3", "#e67e80", "#e69875",
            "#dbbc7f", "#a7c080", "#7fbbb3", "#d699b6", "#d699b6", "#83c092",
        ],
        primary: "cyan",
        secondary: "green",
    },
];

impl Theme {
    /// The default theme, dooit-nord
    pub fn nord() -> Self {
        Theme::builtin(BUILTIN_THEMES[0]).expect("nord is built in")
    }

    /// A built-in theme by name
    pub fn builtin(name: &str) -> Option<Self> {
        let builtin = BUILTINS.iter().find(|b| b.name == name)?;
        // every slot is set from the table below
        let black = Color::Rgb(0, 0, 0);
        let mut theme = Theme {
            name: builtin.name.into(),
            background1: black,
            background2: black,
            background3: black,
            foreground1: black,
            foreground2: black,
            foreground3: black,
            red: black,
            orange: black,
            yellow: black,
            green: black,
            blue: black,
            purple: black,
            magenta: black,
            cyan: black,
            primary: black,
            secondary: black,
        };
        for (name, value) in COLOR_NAMES.iter().zip(builtin.colors) {
            theme.set(name, hex(value));
        }
        theme.primary = theme.get(builtin.primary)?;
        theme.secondary = theme.get(builtin.secondary)?;
        Some(theme)
    }

    /// Every built-in theme, the default first
    pub fn builtins() -> Vec<Self> {
        BUILTIN_THEMES
            .iter()
            .filter_map(|name| Theme::builtin(name))
            .collect()
    }

    /// The colour a colour setting names: a theme colour name (`"primary"`),
    /// `#RRGGBB` or `#RGB`
    ///
    /// Settings keep the name and look it up when drawing, so switching
    /// themes recolours them too.
    pub fn resolve(&self, value: &str) -> Option<Color> {
        self.get(value).or_else(|| parse_hex(value))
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
    fn built_in_themes_pick_their_accents() {
        let names: Vec<String> = Theme::builtins().into_iter().map(|t| t.name).collect();
        assert_eq!(names, BUILTIN_THEMES);
        let gruvbox = Theme::builtin("dooit-gruvbox").unwrap();
        assert_eq!(gruvbox.background1, Color::Rgb(0x28, 0x28, 0x28));
        assert_eq!(gruvbox.primary, gruvbox.yellow);
        assert_eq!(gruvbox.secondary, gruvbox.blue);
        let dracula = Theme::builtin("dooit-dracula").unwrap();
        assert_eq!(dracula.primary, Color::Rgb(0xbd, 0x93, 0xf9));
        assert_eq!(dracula.secondary, Color::Rgb(0x8b, 0xe9, 0xfd));
        let everforest = Theme::builtin("dooit-everforest").unwrap();
        assert_eq!(everforest.secondary, everforest.green);
        assert_eq!(everforest.foreground3, Color::Rgb(0xfd, 0xf6, 0xe3));
        assert!(Theme::builtin("dooit-nope").is_none());
    }

    #[test]
    fn colour_settings_resolve_names_and_hex() {
        let theme = Theme::nord();
        assert_eq!(theme.resolve("primary"), Some(theme.cyan));
        assert_eq!(theme.resolve("#f00"), Some(Color::Rgb(255, 0, 0)));
        assert_eq!(theme.resolve("crimson"), None);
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

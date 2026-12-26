//! The platform widget: the operating system's name and icon
//!
//! dooit-extras' `Platform`, which named Linux distributions from
//! `/etc/os-release` but showed "Unknown" everywhere else; this one also
//! detects Windows and macOS (decision J). The icon's colour is a theme
//! colour name, looked up when the bar is drawn.

use std::sync::OnceLock;

/// An operating system as the widget shows it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformInfo {
    pub name: String,
    /// A Nerd Font glyph
    pub icon: &'static str,
    /// A theme colour name for the icon
    pub color: &'static str,
}

/// dooit-extras' icons; any other system gets a red question mark
const ICONS: &[(&str, &str, &str)] = &[
    ("Windows", "\u{f17a}", "blue"),
    ("macOS", "\u{f179}", "foreground3"),
    ("Linux", "\u{f17c}", "yellow"),
    ("NixOS", "\u{f313}", "cyan"),
    ("Arch Linux", "\u{f303}", "blue"),
    ("Ubuntu", "\u{f31c}", "orange"),
];
const UNKNOWN_ICON: (&str, &str) = ("\u{f128}", "red");

impl PlatformInfo {
    /// The icon and colour for a system's name
    pub fn named(name: &str) -> Self {
        let (icon, color) = ICONS
            .iter()
            .find(|(n, _, _)| *n == name)
            .map_or(UNKNOWN_ICON, |(_, icon, color)| (*icon, *color));
        PlatformInfo {
            name: name.to_string(),
            icon,
            color,
        }
    }

    /// The system dooit runs on, looked up once
    pub fn detect() -> Self {
        static DETECTED: OnceLock<PlatformInfo> = OnceLock::new();
        DETECTED
            .get_or_init(|| PlatformInfo::named(&system_name()))
            .clone()
    }
}

/// "Windows", "macOS", or the distribution's name on Linux and the BSDs
fn system_name() -> String {
    match std::env::consts::OS {
        "windows" => "Windows".into(),
        "macos" => "macOS".into(),
        os => {
            let release = ["/etc/os-release", "/usr/lib/os-release"]
                .iter()
                .find_map(|path| std::fs::read_to_string(path).ok());
            release
                .as_deref()
                .and_then(os_release_name)
                .unwrap_or_else(|| fallback_name(os))
        }
    }
}

/// The `NAME` of an os-release file, unquoted
pub fn os_release_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("NAME="))
        .map(|value| value.trim().trim_matches(['"', '\'']).to_string())
        .filter(|name| !name.is_empty())
}

/// A system without an os-release file: "Linux", "Freebsd", ...
fn fallback_name(os: &str) -> String {
    match os {
        "linux" => "Linux".into(),
        _ => {
            let mut chars = os.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_else(|| "Unknown".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_systems_have_their_icon_and_colour() {
        let arch = PlatformInfo::named("Arch Linux");
        assert_eq!((arch.icon, arch.color), ("\u{f303}", "blue"));
        let mac = PlatformInfo::named("macOS");
        assert_eq!((mac.icon, mac.color), ("\u{f179}", "foreground3"));
        let other = PlatformInfo::named("Fedora Linux");
        assert_eq!((other.icon, other.color), ("\u{f128}", "red"));
    }

    #[test]
    fn os_release_names_are_unquoted() {
        let text = "PRETTY_NAME=\"Arch Linux\"\nNAME=\"Arch Linux\"\nID=arch\n";
        assert_eq!(os_release_name(text).as_deref(), Some("Arch Linux"));
        assert_eq!(os_release_name("NAME=NixOS\n").as_deref(), Some("NixOS"));
        assert_eq!(os_release_name("ID=x\n"), None);
    }

    #[test]
    fn the_running_system_is_named() {
        let name = PlatformInfo::detect().name;
        assert!(!name.is_empty());
        if cfg!(windows) {
            assert_eq!(name, "Windows");
        } else if cfg!(target_os = "macos") {
            assert_eq!(name, "macOS");
        }
        assert_eq!(fallback_name("freebsd"), "Freebsd");
    }
}

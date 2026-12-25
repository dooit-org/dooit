//! Key names, key sequences and the key map
//!
//! Key names follow the Python version (Textual's names): a printable character
//! is itself (`j`, `G`, `?`, ` `), anything else has a name (`tab`, `escape`,
//! `ctrl+s`). In bindings, multi-character names are wrapped in `<...>`, so
//! `gg` is two presses of `g` and `<ctrl+s>` is one key.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Dooit's name for a key press
pub fn key_name(event: &KeyEvent) -> String {
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    let alt = event.modifiers.contains(KeyModifiers::ALT);
    let shift = event.modifiers.contains(KeyModifiers::SHIFT);

    let base = match event.code {
        KeyCode::Char(c) if !ctrl && !alt => return c.to_string(),
        KeyCode::Char(c) => c.to_ascii_lowercase().to_string(),
        KeyCode::Tab => "tab".into(),
        KeyCode::BackTab => return "shift+tab".into(),
        KeyCode::Enter => "enter".into(),
        KeyCode::Esc => "escape".into(),
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Delete => "delete".into(),
        KeyCode::Insert => "insert".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::PageUp => "pageup".into(),
        KeyCode::PageDown => "pagedown".into(),
        KeyCode::F(n) => format!("f{n}"),
        _ => "unknown".into(),
    };

    let mut name = String::new();
    if ctrl {
        name.push_str("ctrl+");
    }
    if alt {
        name.push_str("alt+");
    }
    if shift && !matches!(event.code, KeyCode::Char(_)) {
        name.push_str("shift+");
    }
    name.push_str(&base);
    name
}

/// Splits a binding like `gg` or `<ctrl+s>x` into key names
pub fn parse_sequence(binding: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = binding;

    while let Some(c) = rest.chars().next() {
        if c == '<' {
            if let Some(end) = rest[1..].find('>') {
                let name = &rest[1..end + 1];
                if !name.is_empty() {
                    keys.push(name.to_string());
                    rest = &rest[end + 2..];
                    continue;
                }
            }
        }
        keys.push(c.to_string());
        rest = &rest[c.len_utf8()..];
    }

    keys
}

/// What a key sequence runs
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub action: String,
    pub args: Vec<String>,
    /// Shown in the help screen; falls back to the action's own description
    pub help: Option<String>,
    pub group: Option<String>,
}

impl Binding {
    pub fn action(name: &str) -> Self {
        Binding {
            action: name.to_string(),
            args: Vec::new(),
            help: None,
            group: None,
        }
    }
}

/// Result of feeding a key to the key map
#[derive(Clone, Debug, PartialEq)]
pub enum Lookup {
    /// A binding matched; run it
    Run(Binding),
    /// The keys so far start one or more longer bindings
    Pending,
    /// Nothing matched; the sequence was reset
    NoMatch,
}

#[derive(Clone, Debug, Default)]
pub struct KeyMap {
    bindings: Vec<(Vec<String>, Binding)>,
    pending: Vec<String>,
}

impl KeyMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Binds (or rebinds) a sequence written like `gg` or `<ctrl+s>`
    pub fn bind(&mut self, sequence: &str, binding: Binding) {
        let keys = parse_sequence(sequence);
        self.bindings.retain(|(k, _)| *k != keys);
        self.bindings.push((keys, binding));
    }

    pub fn unbind(&mut self, sequence: &str) {
        let keys = parse_sequence(sequence);
        self.bindings.retain(|(k, _)| *k != keys);
    }

    pub fn bindings(&self) -> impl Iterator<Item = (&[String], &Binding)> {
        self.bindings.iter().map(|(k, b)| (k.as_slice(), b))
    }

    pub fn pending(&self) -> &[String] {
        &self.pending
    }

    pub fn clear_pending(&mut self) {
        self.pending.clear();
    }

    /// Feeds one key press
    pub fn feed(&mut self, key: &str) -> Lookup {
        if key == "escape" && !self.pending.is_empty() {
            self.pending.clear();
            return Lookup::NoMatch;
        }

        self.pending.push(key.to_string());
        let candidates: Vec<&(Vec<String>, Binding)> = self
            .bindings
            .iter()
            .filter(|(keys, _)| keys.starts_with(&self.pending))
            .collect();

        match candidates.as_slice() {
            [] => {
                self.pending.clear();
                Lookup::NoMatch
            }
            [(keys, binding)] if *keys == self.pending => {
                let binding = binding.clone();
                self.pending.clear();
                Lookup::Run(binding)
            }
            _ => Lookup::Pending,
        }
    }
}

/// The built-in bindings, as in the Python default config
pub fn default_keymap() -> KeyMap {
    let mut map = KeyMap::new();
    for (keys, action) in DEFAULT_KEYS {
        map.bind(keys, Binding::action(action));
    }
    map
}

pub const DEFAULT_KEYS: &[(&str, &str)] = &[
    ("<tab>", "switch_focus"),
    ("j", "move_down"),
    ("k", "move_up"),
    ("gg", "go_to_top"),
    ("G", "go_to_bottom"),
    ("i", "edit_description"),
    ("d", "edit_due"),
    ("r", "edit_recurrence"),
    ("e", "edit_effort"),
    ("a", "add_sibling"),
    ("A", "add_child_node"),
    ("xx", "remove_node"),
    ("K", "shift_up"),
    ("J", "shift_down"),
    ("z", "toggle_expand"),
    ("Z", "toggle_expand_parent"),
    ("c", "toggle_complete"),
    ("=", "increase_urgency"),
    ("+", "increase_urgency"),
    ("-", "decrease_urgency"),
    ("_", "decrease_urgency"),
    ("y", "copy_description_to_clipboard"),
    ("Y", "copy_model"),
    ("p", "paste_model_below"),
    ("P", "paste_model_above"),
    ("/", "start_search"),
    ("<ctrl+s>", "start_sort"),
    ("?", "show_help"),
    ("<ctrl+q>", "quit"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> String {
        key_name(&KeyEvent::new(code, modifiers))
    }

    #[test]
    fn key_names_match_the_python_version() {
        assert_eq!(press(KeyCode::Char('j'), KeyModifiers::NONE), "j");
        assert_eq!(press(KeyCode::Char('G'), KeyModifiers::SHIFT), "G");
        assert_eq!(press(KeyCode::Char(' '), KeyModifiers::NONE), " ");
        assert_eq!(press(KeyCode::Char('s'), KeyModifiers::CONTROL), "ctrl+s");
        assert_eq!(press(KeyCode::Tab, KeyModifiers::NONE), "tab");
        assert_eq!(press(KeyCode::Esc, KeyModifiers::NONE), "escape");
        assert_eq!(press(KeyCode::Left, KeyModifiers::CONTROL), "ctrl+left");
    }

    #[test]
    fn sequences_split_into_keys() {
        assert_eq!(parse_sequence("gg"), ["g", "g"]);
        assert_eq!(parse_sequence("<ctrl+s>"), ["ctrl+s"]);
        assert_eq!(parse_sequence("<tab>x"), ["tab", "x"]);
        assert_eq!(parse_sequence("<"), ["<"]);
        assert_eq!(parse_sequence("<>"), ["<", ">"]);
    }

    #[test]
    fn multi_key_bindings_wait_for_the_rest() {
        let mut map = default_keymap();
        assert_eq!(map.feed("g"), Lookup::Pending);
        assert_eq!(map.feed("g"), Lookup::Run(Binding::action("go_to_top")));
        assert!(map.pending().is_empty());
    }

    #[test]
    fn escape_clears_a_pending_sequence() {
        let mut map = default_keymap();
        map.feed("x");
        assert_eq!(map.feed("escape"), Lookup::NoMatch);
        assert_eq!(map.feed("x"), Lookup::Pending);
    }

    #[test]
    fn an_unknown_key_resets_the_sequence() {
        let mut map = default_keymap();
        map.feed("g");
        assert_eq!(map.feed("q"), Lookup::NoMatch);
        assert_eq!(map.feed("j"), Lookup::Run(Binding::action("move_down")));
    }

    #[test]
    fn rebinding_replaces_the_old_binding() {
        let mut map = default_keymap();
        map.bind("j", Binding::action("move_up"));
        assert_eq!(map.feed("j"), Lookup::Run(Binding::action("move_up")));
        map.unbind("j");
        assert_eq!(map.feed("j"), Lookup::NoMatch);
    }
}

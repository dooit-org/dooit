//! A single-line text input, with the Python version's editor keys
//!
//! Positions count characters (not bytes or columns), like Python strings.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    value: Vec<char>,
    cursor: usize,
}

impl Input {
    /// An input holding `value`, with the cursor at the end
    pub fn new(value: &str) -> Self {
        let value: Vec<char> = value.chars().collect();
        let cursor = value.len();
        Input { value, cursor }
    }

    pub fn value(&self) -> String {
        self.value.iter().collect()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// How many characters the value has
    pub fn len(&self) -> usize {
        self.value.len()
    }

    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    /// The value trimmed like Python's `render()` (spaces up to the cursor
    /// stay), and the cursor's character position in it
    pub fn render(&self) -> (String, usize) {
        let (v, c) = (&self.value, self.cursor);
        let text = |c: &char| !c.is_whitespace();
        let start = v.iter().position(text).map_or(c, |i| c.min(i));
        let end = v.iter().rposition(text).map_or(c, |i| c.max(i + 1));
        (v[start..end].iter().collect(), c - start)
    }

    /// Inserts text where the cursor is
    pub fn insert(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let count = chars.len();
        self.value.splice(self.cursor..self.cursor, chars);
        self.cursor += count;
    }

    /// Handles a key press, by its dooit name; unknown keys are ignored
    pub fn keypress(&mut self, key: &str) {
        match key {
            "left" => self.backward(false, false),
            "ctrl+left" => self.backward(true, false),
            "backspace" => self.backward(false, true),
            "ctrl+w" => self.backward(true, true),
            "right" => self.forward(false, false),
            "ctrl+right" => self.forward(true, false),
            "delete" => self.forward(false, true),
            "ctrl+delete" => self.forward(true, true),
            "ctrl+l" => {
                self.value.clear();
                self.cursor = 0;
            }
            "home" => self.cursor = 0,
            "end" => self.cursor = self.value.len(),
            "tab" => self.insert("\t"),
            "space" => self.insert(" "),
            _ if key.chars().count() == 1 => self.insert(key),
            _ => {}
        }
    }

    /// Moves left a character or to the start of the word, maybe deleting
    fn backward(&mut self, word: bool, delete: bool) {
        let prev = self.cursor;
        if !word {
            self.cursor = self.cursor.saturating_sub(1);
        } else {
            let v = &self.value;
            while self.cursor > 0 {
                let c = self.cursor;
                if v[c - 1] != ' ' && (c == 1 || v[c - 2] == ' ') {
                    self.cursor -= 1;
                    break;
                }
                self.cursor -= 1;
            }
        }
        if delete {
            self.value.drain(self.cursor..prev);
        }
    }

    /// Moves right a character or past the next space run, maybe deleting
    fn forward(&mut self, word: bool, delete: bool) {
        let prev = self.cursor;
        let len = self.value.len();
        if !word {
            self.cursor = (self.cursor + 1).min(len);
        } else {
            let v = &self.value;
            while self.cursor < len {
                let c = self.cursor;
                if c != prev && v[c - 1] == ' ' && (c == len - 1 || v[c] != ' ') {
                    break;
                }
                self.cursor += 1;
            }
        }
        if delete {
            self.value.drain(prev..self.cursor);
            // the cursor never really moved
            self.cursor = prev;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An input from text where `|` marks the cursor
    fn at(text: &str) -> Input {
        let cursor = text.chars().position(|c| c == '|').unwrap();
        let value: Vec<char> = text.chars().filter(|&c| c != '|').collect();
        Input { value, cursor }
    }

    /// The rendered text with `|` where the cursor is
    fn shown(input: &Input) -> String {
        let (mut text, cursor) = input.render();
        let byte = text
            .char_indices()
            .nth(cursor)
            .map_or(text.len(), |(i, _)| i);
        text.insert(byte, '|');
        text
    }

    fn after(text: &str, keys: &[&str]) -> String {
        let mut input = at(text);
        for key in keys {
            input.keypress(key);
        }
        shown(&input)
    }

    #[test]
    fn new_inputs_put_the_cursor_at_the_end() {
        let input = Input::new("abc");
        assert_eq!(input.cursor(), 3);
        assert_eq!(shown(&input), "abc|");
    }

    #[test]
    fn typing_inserts_at_the_cursor() {
        assert_eq!(after("ac|", &["left", "b"]), "ab|c");
        assert_eq!(after("|", &["h", "é", " ", "!"]), "hé !|");
        assert_eq!(after("a|", &["tab"]), "a\t|");
        assert_eq!(after("a|", &["space"]), "a |");
        // names of other keys aren't text
        assert_eq!(after("a|", &["up", "f5", "ctrl+x"]), "a|");
    }

    #[test]
    fn single_character_moves_stop_at_the_ends() {
        assert_eq!(after("ab|", &["right"]), "ab|");
        assert_eq!(after("|ab", &["left"]), "|ab");
        assert_eq!(after("ab|", &["left", "left", "left"]), "|ab");
        assert_eq!(after("a|b", &["home"]), "|ab");
        assert_eq!(after("a|b", &["end"]), "ab|");
    }

    #[test]
    fn word_moves_like_python() {
        assert_eq!(after("one two three|", &["ctrl+left"]), "one two |three");
        assert_eq!(after("one two |three", &["ctrl+left"]), "one |two three");
        assert_eq!(after("one  two|", &["ctrl+left"]), "one  |two");
        assert_eq!(after("  one|", &["ctrl+left", "ctrl+left"]), "|  one");
        assert_eq!(after("|one two three", &["ctrl+right"]), "one |two three");
        assert_eq!(after("one |two three", &["ctrl+right"]), "one two |three");
        assert_eq!(after("one two |three", &["ctrl+right"]), "one two three|");
        assert_eq!(after("|one  two", &["ctrl+right"]), "one  |two");
        // with no word after the space, it runs to the end
        assert_eq!(after("|ab ", &["ctrl+right"]), "ab |");
    }

    #[test]
    fn deleting() {
        assert_eq!(after("abc|", &["backspace"]), "ab|");
        assert_eq!(after("|abc", &["backspace"]), "|abc");
        assert_eq!(after("a|bc", &["delete"]), "a|c");
        assert_eq!(after("abc|", &["delete"]), "abc|");
        assert_eq!(after("one two|", &["ctrl+w"]), "one |");
        assert_eq!(after("one two |", &["ctrl+w"]), "one |");
        assert_eq!(after("one tw|o", &["ctrl+w"]), "one |o");
        assert_eq!(after("|one two", &["ctrl+delete"]), "|two");
        assert_eq!(after("one |two three", &["ctrl+delete"]), "one |three");
        assert_eq!(after("on|e two", &["ctrl+l"]), "|");
    }

    #[test]
    fn rendering_trims_like_python() {
        assert_eq!(shown(&at("  a b  |")), "a b  |");
        assert_eq!(shown(&at("a| b ")), "a| b");
        assert_eq!(shown(&at("|  a ")), "|  a");
        assert_eq!(shown(&at("|")), "|");
    }
}

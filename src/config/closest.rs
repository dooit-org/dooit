//! "Did you mean ...?": the closest valid word to a mistyped one

/// How alike two words must be, from 0 to 1 (as difflib's default cutoff,
/// which the Python TOML loader used)
const CUTOFF: f64 = 0.6;

/// The valid word most like `word`, if any is alike enough
pub fn closest<'a>(word: &str, valid: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let scored = valid
        .into_iter()
        .map(|v| (strsim::normalized_damerau_levenshtein(word, v), v));
    let (score, best) = scored.max_by(|a, b| a.0.total_cmp(&b.0))?;
    (score >= CUTOFF).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_the_closest_word() {
        let valid = ["dooit-nord", "dooit-gruvbox", "dooit-catppuccin"];
        assert_eq!(closest("dooit-gruvbx", valid), Some("dooit-gruvbox"));
        assert_eq!(closest("nothing-alike", ["abc"]), None);
        assert_eq!(closest("clok", ["clock", "date", "user"]), Some("clock"));
        assert_eq!(closest("nope", ["none", "no_op", "notify"]), Some("none"));
        assert_eq!(
            closest("descripton", ["due", "description"]),
            Some("description")
        );
        assert_eq!(closest("efort", ["effort", "urgency"]), Some("effort"));
    }

    #[test]
    fn swapped_letters_count_once() {
        assert_eq!(
            closest("mvoe_down", ["move_up", "move_down"]),
            Some("move_down")
        );
    }
}

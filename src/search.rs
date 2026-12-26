//! Matching descriptions against a search query
//!
//! Smart case (decision E): a query with no capital letters ignores case, one
//! with a capital letter matches case exactly. Python matched case exactly
//! every time.

use std::ops::Range;

/// Whether `text` contains the query, with smart case
///
/// An empty query matches everything, so a cleared search dims nothing.
pub fn matches(query: &str, text: &str) -> bool {
    query.is_empty() || !ranges(query, text).is_empty()
}

/// Where the query is in `text`, with smart case, as character ranges that
/// don't overlap; none for an empty query
pub fn ranges(query: &str, text: &str) -> Vec<Range<usize>> {
    let exact = query.chars().any(char::is_uppercase);
    let fold = |c: char| match exact {
        true => c,
        false => c.to_lowercase().next().unwrap_or(c),
    };
    let query: Vec<char> = query.chars().map(fold).collect();
    let text: Vec<char> = text.chars().map(fold).collect();
    let (mut found, mut i, n) = (Vec::new(), 0, query.len());
    while let Some(j) = (i..text.len()).find(|&j| n > 0 && text[j..].starts_with(&query)) {
        found.push(j..j + n);
        i = j + n;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lowercase_query_ignores_case() {
        assert!(matches("milk", "Buy MILK"));
        assert!(matches("buy", "Buy milk"));
        assert!(!matches("bread", "Buy milk"));
    }

    #[test]
    fn a_query_with_a_capital_matches_case_exactly() {
        assert!(matches("Buy", "Buy milk"));
        assert!(!matches("Buy", "buy milk"));
        assert!(!matches("MILK", "Buy milk"));
        assert!(matches("b M", "Bob Marley"));
        assert!(!matches("b M", "bob marley"));
    }

    #[test]
    fn ranges_are_where_the_matches_are_in_characters() {
        assert_eq!(ranges("m", "Call mom"), [5..6, 7..8]);
        assert_eq!(ranges("été", "Un ÉTÉ, été"), [3..6, 8..11]);
        assert_eq!(ranges("aa", "aaaa"), [0..2, 2..4]);
        assert_eq!(ranges("Mom", "Call mom"), []);
        assert_eq!(ranges("", "abc"), []);
    }

    #[test]
    fn an_empty_query_matches_everything() {
        assert!(matches("", ""));
        assert!(matches("", "anything"));
    }

    #[test]
    fn non_ascii_letters_follow_the_same_rule() {
        assert!(matches("été", "Un ÉTÉ chaud"));
        assert!(!matches("Été", "un été chaud"));
    }
}

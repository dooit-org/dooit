//! Matching descriptions against a search query
//!
//! Smart case (decision E): a query with no capital letters ignores case, one
//! with a capital letter matches case exactly. Python matched case exactly
//! every time.

/// Whether `text` contains the query, with smart case
///
/// An empty query matches everything, so a cleared search dims nothing.
pub fn matches(query: &str, text: &str) -> bool {
    if query.chars().any(char::is_uppercase) {
        text.contains(query)
    } else {
        text.to_lowercase().contains(query)
    }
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

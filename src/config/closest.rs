//! "Did you mean ...?": the closest valid word to a mistyped one
//!
//! A port of Python's `difflib.get_close_matches(word, valid, n=1)`, which the
//! Python TOML loader used, so both versions suggest the same words. Its
//! `SequenceMatcher` has no junk heuristics for short strings, so only the
//! longest-match recursion is needed.

/// How alike two words must be (difflib's default cutoff)
const CUTOFF: f64 = 0.6;

/// The valid word most like `word`, if any is alike enough
pub fn closest<'a>(word: &str, valid: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word: Vec<char> = word.chars().collect();
    let mut best: Option<(f64, &str)> = None;
    for candidate in valid {
        let chars: Vec<char> = candidate.chars().collect();
        let score = ratio(&chars, &word);
        if score < CUTOFF {
            continue;
        }
        // like `heapq.nlargest` over `(score, word)`: ties go to the larger word
        let better = match best {
            None => true,
            Some((s, w)) => score > s || (score == s && candidate > w),
        };
        if better {
            best = Some((score, candidate));
        }
    }
    best.map(|(_, w)| w)
}

/// `SequenceMatcher(None, a, b).ratio()`
fn ratio(a: &[char], b: &[char]) -> f64 {
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    2.0 * matching_chars(a, b, 0, a.len(), 0, b.len()) as f64 / total as f64
}

/// Total size of the matching blocks, found the way `get_matching_blocks`
/// does: the longest match, then the same on each side of it
fn matching_chars(a: &[char], b: &[char], alo: usize, ahi: usize, blo: usize, bhi: usize) -> usize {
    let (i, j, size) = longest_match(a, b, alo, ahi, blo, bhi);
    if size == 0 {
        return 0;
    }
    let mut total = size;
    if alo < i && blo < j {
        total += matching_chars(a, b, alo, i, blo, j);
    }
    if i + size < ahi && j + size < bhi {
        total += matching_chars(a, b, i + size, ahi, j + size, bhi);
    }
    total
}

/// `find_longest_match`: the earliest longest block in `a`, then in `b`
fn longest_match(
    a: &[char],
    b: &[char],
    alo: usize,
    ahi: usize,
    blo: usize,
    bhi: usize,
) -> (usize, usize, usize) {
    let (mut best_i, mut best_j, mut best_size) = (alo, blo, 0);
    // run lengths of matches ending at each position of b, for the previous i
    let mut previous = vec![0usize; b.len() + 1];
    for (i, &ac) in a.iter().enumerate().take(ahi).skip(alo) {
        let mut current = vec![0usize; b.len() + 1];
        for (j, &bc) in b.iter().enumerate().take(bhi).skip(blo) {
            if ac != bc {
                continue;
            }
            let k = if j > blo { previous[j - 1] } else { 0 } + 1;
            current[j] = k;
            if k > best_size {
                (best_i, best_j, best_size) = (i + 1 - k, j + 1 - k, k);
            }
        }
        previous = current;
    }
    (best_i, best_j, best_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(a: &str, b: &str) -> f64 {
        let a: Vec<char> = a.chars().collect();
        let b: Vec<char> = b.chars().collect();
        ratio(&a, &b)
    }

    #[test]
    fn ratios_match_difflib() {
        // values from Python's difflib.SequenceMatcher(None, a, b).ratio()
        assert_eq!(r("abcd", "bcde"), 0.75);
        assert!((r("descripton", "description") - 0.9523809523809523).abs() < 1e-12);
        assert!((r("remove_nod", "remove_node") - 0.9523809523809523).abs() < 1e-12);
        assert_eq!(r("", ""), 1.0);
        assert_eq!(r("abc", "xyz"), 0.0);
    }

    #[test]
    fn suggests_the_closest_word() {
        let valid = ["dooit-nord", "dooit-gruvbox", "dooit-catppuccin"];
        assert_eq!(closest("dooit-gruvbx", valid), Some("dooit-gruvbox"));
        assert_eq!(closest("nothing-alike", ["abc"]), None);
        assert_eq!(closest("clok", ["clock", "date", "user"]), Some("clock"));
    }

    #[test]
    fn ties_go_to_the_larger_word_like_difflib() {
        // "ab" vs "ac" and "ab" vs "ad" both score 0.5... use a 0.67 tie
        assert_eq!(closest("abc", ["abd", "abe"]), Some("abe"));
    }
}

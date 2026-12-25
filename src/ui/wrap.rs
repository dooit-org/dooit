//! Word wrapping, the way Rich wraps text
//!
//! A port of Rich's `Text.wrap` (`divide_line`, `rstrip_end`, `truncate`), so
//! wrapped text breaks on the same columns as the Python version. A "word" is
//! Rich's: leading spaces, the word, and its trailing spaces. A word fits when
//! its non-space part fits; trailing spaces past the edge are dropped.

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

/// What happens to a word wider than the whole line
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    /// Split it across lines (Rich's default for plain text)
    Fold,
    /// Cut it short with `…` (Rich's default inside table cells)
    Ellipsis,
}

type StyledChar = (char, Style);

fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

fn cells(chars: &[StyledChar]) -> usize {
    chars.iter().map(|&(c, _)| char_width(c)).sum()
}

/// Word-wraps a styled line to `width` columns, as Rich's `Text` does;
/// always at least one line
pub fn wrap(line: &Line<'static>, width: usize, overflow: Overflow) -> Vec<Line<'static>> {
    wrap_with(line, width, overflow, false)
}

/// Word-wraps like Textual's `Content` (what a `Static` widget shows): the
/// same breaks as Rich, but every line except the last loses its trailing
/// spaces
pub fn wrap_content(line: &Line<'static>, width: usize) -> Vec<Line<'static>> {
    wrap_with(line, width, Overflow::Fold, true)
}

fn wrap_with(
    line: &Line<'static>,
    width: usize,
    overflow: Overflow,
    strip_broken: bool,
) -> Vec<Line<'static>> {
    let width = width.max(1);
    let chars: Vec<StyledChar> = line
        .spans
        .iter()
        .flat_map(|s| {
            let style = line.style.patch(s.style);
            s.content.chars().map(move |c| (c, style))
        })
        .collect();

    let breaks = divide_line(&chars, width, overflow == Overflow::Fold);
    let last = breaks.len();
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, end) in breaks.into_iter().chain([chars.len()]).enumerate() {
        let mut piece = chars[start..end].to_vec();
        start = end;
        if strip_broken {
            if i != last {
                let spaces = piece
                    .iter()
                    .rev()
                    .take_while(|(c, _)| c.is_whitespace())
                    .count();
                piece.truncate(piece.len() - spaces);
            }
            truncate(&mut piece, width, overflow);
            rstrip_end(&mut piece, width);
        } else {
            rstrip_end(&mut piece, width);
            truncate(&mut piece, width, overflow);
        }
        lines.push(to_line(piece));
    }
    lines
}

/// Where to break the text (character offsets), like Rich's `divide_line`
fn divide_line(chars: &[StyledChar], width: usize, fold: bool) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut offset = 0;

    for (mut start, end) in words(chars) {
        let word = &chars[start..end];
        let trimmed = word.len()
            - word
                .iter()
                .rev()
                .take_while(|(c, _)| c.is_whitespace())
                .count();
        let word_length = cells(&word[..trimmed]);

        if width.saturating_sub(offset) >= word_length {
            offset += cells(word);
        } else if word_length > width {
            if fold {
                let pieces = chop_cells(word, width);
                let last = pieces.len() - 1;
                for (i, piece) in pieces.into_iter().enumerate() {
                    if start > 0 {
                        breaks.push(start);
                    }
                    if i == last {
                        offset = cells(piece);
                    } else {
                        start += piece.len();
                    }
                }
            } else {
                if start > 0 {
                    breaks.push(start);
                }
                offset = cells(word);
            }
        } else if offset > 0 && start > 0 {
            breaks.push(start);
            offset = cells(word);
        }
    }
    breaks
}

/// Rich's words: `\s*\S+\s*` matched from the start, as (start, end)
fn words(chars: &[StyledChar]) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    let mut i = 0;
    loop {
        let start = i;
        while i < chars.len() && chars[i].0.is_whitespace() {
            i += 1;
        }
        let word_start = i;
        while i < chars.len() && !chars[i].0.is_whitespace() {
            i += 1;
        }
        if i == word_start {
            return words;
        }
        while i < chars.len() && chars[i].0.is_whitespace() {
            i += 1;
        }
        words.push((start, i));
    }
}

/// Splits a word into pieces at most `width` cells wide
fn chop_cells(word: &[StyledChar], width: usize) -> Vec<&[StyledChar]> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (i, &(c, _)) in word.iter().enumerate() {
        let w = char_width(c);
        if used + w > width && i > start {
            pieces.push(&word[start..i]);
            start = i;
            used = 0;
        }
        used += w;
    }
    pieces.push(&word[start..]);
    pieces
}

/// Drops trailing spaces that stick out past `width` (Rich counts
/// characters here, not cells)
fn rstrip_end(piece: &mut Vec<StyledChar>, width: usize) {
    if piece.len() > width {
        let excess = piece.len() - width;
        let spaces = piece
            .iter()
            .rev()
            .take_while(|(c, _)| c.is_whitespace())
            .count();
        piece.truncate(piece.len() - spaces.min(excess));
    }
}

/// Cuts a line down to `width` cells, ending with `…` for `Ellipsis`
fn truncate(piece: &mut Vec<StyledChar>, width: usize, overflow: Overflow) {
    if cells(piece) <= width {
        return;
    }
    let keep = match overflow {
        Overflow::Fold => width,
        Overflow::Ellipsis => width - 1,
    };
    let mut used = 0;
    let mut cut = 0;
    while cut < piece.len() && used + char_width(piece[cut].0) <= keep {
        used += char_width(piece[cut].0);
        cut += 1;
    }
    // the `…` keeps the style of the character it replaces
    let style = piece.get(cut).map_or(Style::new(), |&(_, s)| s);
    piece.truncate(cut);
    // a wide character that didn't fit leaves a space, as in Rich
    piece.extend(std::iter::repeat_n((' ', style), keep - used));
    if overflow == Overflow::Ellipsis {
        piece.push(('…', style));
    }
}

fn to_line(chars: Vec<StyledChar>) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (c, style) in chars {
        match spans.last_mut() {
            Some(last) if last.style == style => last.content.to_mut().push(c),
            _ => spans.push(Span::styled(c.to_string(), style)),
        }
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped(text: &str, width: usize, overflow: Overflow) -> Vec<String> {
        wrap(&Line::from(text.to_string()), width, overflow)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn words_move_to_the_next_line_when_they_dont_fit() {
        assert_eq!(
            wrapped("Paste the copied node", 10, Overflow::Fold),
            ["Paste the ", "copied ", "node"]
        );
    }

    #[test]
    fn long_words_fold_or_get_an_ellipsis() {
        assert_eq!(wrapped("abcdefgh", 3, Overflow::Fold), ["abc", "def", "gh"]);
        assert_eq!(wrapped("abcdefgh", 3, Overflow::Ellipsis), ["ab…"]);
        assert_eq!(wrapped("Space 1", 1, Overflow::Ellipsis), ["…", "1"]);
    }

    #[test]
    fn spaces_past_the_edge_are_dropped() {
        assert_eq!(wrapped("ab   cd", 2, Overflow::Fold), ["ab", "cd"]);
        assert_eq!(wrapped("ab cd", 3, Overflow::Fold), ["ab ", "cd"]);
    }

    #[test]
    fn leading_spaces_belong_to_the_first_word() {
        assert_eq!(
            wrapped("     Thanks for using", 12, Overflow::Fold),
            ["     Thanks ", "for using"]
        );
    }

    #[test]
    fn textual_drops_spaces_where_it_breaks() {
        let lines: Vec<String> = wrap_content(&Line::from("Welcome to Dooit! "), 12)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert_eq!(lines, ["Welcome to", "Dooit! "]);
    }

    #[test]
    fn empty_text_is_one_empty_line() {
        assert_eq!(wrapped("", 5, Overflow::Fold), [""]);
        assert_eq!(wrapped("   ", 5, Overflow::Fold), ["   "]);
    }

    #[test]
    fn the_ellipsis_keeps_the_style_it_replaces() {
        let bold = Style::new().bold();
        let line = Line::from(vec![Span::raw("ab"), Span::styled("cd", bold)]);
        let lines = wrap(&line, 3, Overflow::Ellipsis);
        assert_eq!(lines[0].spans[1], Span::styled("…", bold));
    }
}

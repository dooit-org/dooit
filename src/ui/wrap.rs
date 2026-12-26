//! Word wrapping for styled lines
//!
//! Greedy: words fill a line while they fit, a word wider than the whole
//! line is split, and spaces where a line breaks are dropped. A tab is drawn
//! as four spaces.

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

/// `line` wrapped to `width` columns; always at least one line
pub fn wrap(line: &Line, width: usize) -> Vec<Line<'static>> {
    let chars = styled_chars(line);
    let mut lines = vec![Vec::new()];
    let mut used = 0;
    // each word with the space after it
    for word in chars.split_inclusive(|&(c, _)| c == ' ') {
        let text: usize = word.iter().map(|&(c, _)| c.width().unwrap_or(0)).sum();
        let text = text - usize::from(word.last().is_some_and(|&(c, _)| c == ' '));
        if used > 0 && used + text > width {
            let line = lines.last_mut().expect("never empty");
            while line.last().is_some_and(|&(c, _)| c == ' ') {
                line.pop();
            }
            lines.push(Vec::new());
            used = 0;
        }
        for &(c, style) in word {
            let w = c.width().unwrap_or(0);
            if used + w > width {
                if c == ' ' || width == 0 {
                    continue;
                }
                lines.push(Vec::new());
                used = 0;
            }
            lines.last_mut().expect("never empty").push((c, style));
            used += w;
        }
    }
    lines.iter().map(|chars| join(chars)).collect()
}

/// Each character of `line` with its style; a tab is four spaces
pub fn styled_chars(line: &Line) -> Vec<(char, Style)> {
    let chars = line.spans.iter().flat_map(|span| {
        let style = line.style.patch(span.style);
        let text = span.content.replace('\t', "    ");
        text.chars().map(|c| (c, style)).collect::<Vec<_>>()
    });
    chars.collect()
}

/// Styled characters back into a line, a span per run of one style
pub fn join(chars: &[(char, Style)]) -> Line<'static> {
    let runs = chars.chunk_by(|a, b| a.1 == b.1);
    let span = |run: &[(char, Style)]| {
        Span::styled(run.iter().map(|&(c, _)| c).collect::<String>(), run[0].1)
    };
    Line::from_iter(runs.map(span))
}

/// `line` wrapped to fit after `lead`, its later lines indented as far
pub fn hanging(lead: Line<'static>, line: &Line, width: usize) -> Vec<Line<'static>> {
    let indent = lead.width();
    let mut lead = Some(lead);
    wrap(line, width.saturating_sub(indent))
        .into_iter()
        .map(|part| {
            let mut line = lead.take().unwrap_or_else(|| " ".repeat(indent).into());
            line.spans.extend(part.spans);
            line
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped(text: &str, width: usize) -> Vec<String> {
        wrap(&Line::from(text), width)
            .iter()
            .map(Line::to_string)
            .collect()
    }

    #[test]
    fn words_move_to_the_next_line_when_they_dont_fit() {
        assert_eq!(
            wrapped("Paste the copied node", 10),
            ["Paste the", "copied", "node"]
        );
    }

    #[test]
    fn long_words_are_split() {
        assert_eq!(wrapped("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrapped("ab abcdefgh", 4), ["ab", "abcd", "efgh"]);
    }

    #[test]
    fn spaces_where_a_line_breaks_are_dropped() {
        assert_eq!(wrapped("ab   cd", 2), ["ab", "cd"]);
        assert_eq!(wrapped("ab cd", 3), ["ab", "cd"]);
    }

    #[test]
    fn empty_text_and_no_room_are_one_empty_line() {
        assert_eq!(wrapped("", 5), [""]);
        assert_eq!(wrapped("abc", 0), [""]);
    }

    #[test]
    fn later_lines_hang_under_the_first() {
        let lines = hanging("• ".into(), &Line::from("a message that is too long"), 14);
        let lines: Vec<String> = lines.iter().map(Line::to_string).collect();
        assert_eq!(lines, ["• a message", "  that is too", "  long"]);
    }

    #[test]
    fn styles_and_tabs_survive() {
        let bold = Style::new().bold();
        let line = Line::from(vec![Span::raw("a\tb "), Span::styled("cd", bold)]);
        let lines = wrap(&line, 7);
        assert_eq!(lines[0].to_string(), "a    b");
        assert_eq!(lines[1].spans, [Span::styled("cd", bold)]);
    }
}

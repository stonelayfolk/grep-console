//! Matching: turns text lines into the styled spans the page paints, with the
//! same semantics as the host applies to console lines.
//!
//! - The first enabled whole-line rule that matches styles the whole line.
//! - Every enabled match-only rule then styles its matches; where matches
//!   overlap, the rule declared earlier wins.
//! - Spans use UTF-16 offsets, the units JavaScript strings use.

use crate::rules::{self, Config, LINE_LIMIT};
use regex::Regex;

/// Most lines rendered for one request.
pub const MAX_LINES: usize = 500;
/// Most matches per line (the rest of the line keeps the base style).
const MAX_MATCHES: usize = 200;

/// One styled stretch of a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<u8>,
    pub bg: Option<u8>,
    pub styles: u8,
}

impl Style {
    fn is_empty(&self) -> bool {
        self.fg.is_none() && self.bg.is_none() && self.styles == 0
    }

    fn merge(&mut self, other: &Style) {
        if other.fg.is_some() {
            self.fg = other.fg;
        }
        if other.bg.is_some() {
            self.bg = other.bg;
        }
        self.styles |= other.styles;
    }
}

/// A span of a line: UTF-16 start and end, and the style to paint it with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub s: usize,
    pub e: usize,
    pub style: Style,
}

/// One rendered line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub spans: Vec<Span>,
    /// Style of the whole line, when a whole-line rule matched.
    pub whole: Option<Style>,
}

/// A rule compiled for matching.
pub struct CompiledRule {
    re: Regex,
    style: Style,
    whole_line: bool,
}

/// A line kept by the filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterLine {
    pub number: usize,
    pub text: String,
    pub spans: Vec<Span>,
}

fn compile(config: &Config) -> Vec<CompiledRule> {
    config
        .rules
        .iter()
        .filter(|r| r.enabled && rules::check(r).is_ok())
        .filter_map(|r| {
            let re = rules::build_regex(&r.pattern, r.ignore_case).ok()?;
            Some(CompiledRule {
                re,
                whole_line: r.whole_line,
                style: Style {
                    fg: r.fg_index(),
                    bg: r.bg_index(),
                    styles: rules::style_mask(&r.styles),
                },
            })
        })
        .collect()
}

/// UTF-16 offset of every byte offset that starts a char, plus the end.
fn utf16_offsets(text: &str) -> Vec<u32> {
    let mut map = vec![0u32; text.len() + 1];
    let mut at = 0u32;
    for (i, c) in text.char_indices() {
        map[i] = at;
        at += c.len_utf16() as u32;
    }
    map[text.len()] = at;
    map
}

/// Renders `text` with `config`'s rules. Returns the lines and whether the
/// input was cut to the limits.
pub fn render(config: &Config, text: &str) -> (Vec<Line>, bool) {
    let rules = compile(config);
    let mut lines = Vec::new();
    let mut truncated = false;
    for raw in text.split('\n') {
        if lines.len() >= MAX_LINES {
            truncated = true;
            break;
        }
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let (line, cut) = cap_line(raw);
        truncated |= cut;
        lines.push(highlight_line(&line, &rules));
    }
    if lines.is_empty() {
        lines.push(Line::default());
    }
    (lines, truncated)
}

/// Cuts a line to the characters the host matches.
fn cap_line(line: &str) -> (String, bool) {
    match line.char_indices().nth(LINE_LIMIT) {
        Some((at, _)) => (line[..at].to_owned(), true),
        None => (line.to_owned(), false),
    }
}

fn highlight_line(line: &str, rules: &[CompiledRule]) -> Line {
    let units = line.encode_utf16().count();
    let mut cells = vec![Style::default(); units];
    let mut claimed = vec![false; units];
    let at = utf16_offsets(line);

    let mut whole = None;
    for rule in rules.iter().filter(|r| r.whole_line) {
        if rule.re.is_match(line) {
            whole = Some(rule.style);
            for cell in cells.iter_mut() {
                cell.merge(&rule.style);
            }
            break;
        }
    }

    for rule in rules.iter().filter(|r| !r.whole_line) {
        if rule.style.is_empty() {
            continue;
        }
        for m in rule.re.find_iter(line).take(MAX_MATCHES) {
            let (s, e) = (at[m.start()] as usize, at[m.end()] as usize);
            for i in s..e {
                if !claimed[i] {
                    cells[i].merge(&rule.style);
                    claimed[i] = true;
                }
            }
        }
    }

    Line {
        text: line.to_owned(),
        spans: coalesce(&cells),
        whole,
    }
}

fn coalesce(cells: &[Style]) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let style = cells[i];
        let start = i;
        while i < cells.len() && cells[i] == style {
            i += 1;
        }
        if !style.is_empty() {
            spans.push(Span {
                s: start,
                e: i,
                style,
            });
        }
    }
    spans
}

/// Keeps the lines of `text` that include (or exclude) `pattern`, with the
/// matches highlighted. Returns the lines, the total kept, and whether the
/// list was cut to [`MAX_LINES`].
pub fn filter(
    text: &str,
    pattern: &str,
    mode: &str,
    ignore_case: bool,
) -> Result<(Vec<FilterLine>, usize, bool), String> {
    if pattern.is_empty() {
        return Err("the filter pattern is empty".into());
    }
    if pattern.len() > rules::MAX_PATTERN_BYTES {
        return Err(format!(
            "the pattern is {} bytes; the limit is 512",
            pattern.len()
        ));
    }
    if let Some(problem) = rules::unsupported_syntax(pattern) {
        return Err(problem);
    }
    let re = rules::build_regex(pattern, ignore_case).map_err(|e| e.to_string())?;
    let exclude = mode == "exclude";
    let mut kept = Vec::new();
    let mut total = 0;
    for (i, raw) in text.split('\n').enumerate() {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let (line, _) = cap_line(raw);
        let at = utf16_offsets(&line);
        let mut spans = Vec::new();
        let mut matched = false;
        for m in re.find_iter(&line).take(MAX_MATCHES) {
            matched = true;
            spans.push(Span {
                s: at[m.start()] as usize,
                e: at[m.end()] as usize,
                style: Style::default(),
            });
        }
        if matched != exclude {
            total += 1;
            if kept.len() < MAX_LINES {
                kept.push(FilterLine {
                    number: i + 1,
                    text: line,
                    spans,
                });
            }
        }
    }
    let truncated = total > kept.len();
    Ok((kept, total, truncated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rule;

    fn config(rules: Vec<Rule>) -> Config {
        Config {
            version: 1,
            enabled: true,
            rules,
        }
    }

    fn rule(id: &str, pattern: &str, fg: &str, whole_line: bool) -> Rule {
        Rule {
            id: id.into(),
            name: id.into(),
            pattern: pattern.into(),
            whole_line,
            enabled: true,
            foreground: Some(fg.into()),
            ..Rule::default()
        }
    }

    #[test]
    fn a_whole_line_rule_styles_every_character() {
        let c = config(vec![rule("r", r"\bERROR\b", "red", true)]);
        let (lines, _) = render(&c, "12 ERROR boom");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].whole.map(|s| s.fg), Some(Some(1)));
        assert_eq!(
            lines[0].spans,
            vec![Span {
                s: 0,
                e: 13,
                style: Style {
                    fg: Some(1),
                    bg: None,
                    styles: 0
                }
            }]
        );
    }

    #[test]
    fn match_only_rules_stack_and_the_first_wins_overlaps() {
        let mut a = rule("a", "abc", "red", false);
        a.styles = vec!["bold".into()];
        let mut b = rule("b", "cde", "blue", false);
        b.styles = vec!["italic".into()];
        let c = config(vec![a, b]);
        let (lines, _) = render(&c, "abcde");
        assert_eq!(lines[0].spans.len(), 2);
        assert_eq!((lines[0].spans[0].s, lines[0].spans[0].e), (0, 3));
        assert_eq!(lines[0].spans[0].style.styles, 1);
        assert_eq!((lines[0].spans[1].s, lines[0].spans[1].e), (3, 5));
        assert_eq!(lines[0].spans[1].style.fg, Some(4));
        assert_eq!(lines[0].spans[1].style.styles, 2);
    }

    #[test]
    fn whole_line_is_the_base_for_match_only_spans() {
        let mut whole = rule("w", "boot", "white", true);
        whole.background = Some("red".into());
        whole.styles = vec!["bold".into()];
        let mut m = rule("m", "oot", "bright-yellow", false);
        m.styles = vec!["underline".into()];
        let (lines, _) = render(&config(vec![whole, m]), "boot");
        assert_eq!(lines[0].spans[0].s, 0);
        assert_eq!(lines[0].spans[0].style.bg, Some(1));
        let last = lines[0].spans.last().unwrap();
        assert_eq!((last.s, last.e), (1, 4));
        assert_eq!(last.style.fg, Some(11));
        assert_eq!(last.style.bg, Some(1), "the whole-line background stays");
        assert_eq!(last.style.styles, 1 | 4);
    }

    #[test]
    fn offsets_are_utf16_units() {
        // U+1F600 is two UTF-16 units; each CJK char is one.
        let c = config(vec![rule("e", "ERROR", "red", false)]);
        let (lines, _) = render(&c, "\u{1f600} ERROR\n\u{4e2d}\u{6587}ERROR");
        assert_eq!(lines[0].spans[0].s, 3);
        assert_eq!(lines[1].spans[0].s, 2);
        // U+00E9 is one UTF-16 unit but two bytes.
        let (lines, _) = render(&c, "\u{e9}ERROR");
        assert_eq!(lines[0].spans[0].s, 1);
    }

    #[test]
    fn lines_and_characters_are_capped() {
        let c = config(vec![rule("e", "a", "red", false)]);
        let text = (0..600).map(|_| "line").collect::<Vec<_>>().join("\n");
        let (lines, truncated) = render(&c, &text);
        assert_eq!(lines.len(), MAX_LINES);
        assert!(truncated);

        let long = "x".repeat(LINE_LIMIT + 50);
        let (lines, truncated) = render(&c, &long);
        assert_eq!(lines[0].text.chars().count(), LINE_LIMIT);
        assert!(truncated);
    }

    #[test]
    fn filter_keeps_line_numbers_and_respects_mode_and_case() {
        let text = "INFO start\nERROR one\nerror two\nWARN three";
        let (lines, total, truncated) = filter(text, "error", "include", true).unwrap();
        assert_eq!(total, 2);
        assert!(!truncated);
        assert_eq!(lines[0].number, 2);
        assert_eq!(lines[1].number, 3);
        assert_eq!(lines[1].spans[0].s, 0);

        let (lines, total, _) = filter(text, "error", "exclude", false).unwrap();
        assert_eq!(total, 3);
        assert_eq!(
            lines.iter().map(|l| l.number).collect::<Vec<_>>(),
            vec![1, 2, 4]
        );

        assert!(filter(text, "(", "include", false).is_err());
        assert!(filter(text, "", "include", false).is_err());
    }

    #[test]
    fn filter_caps_the_list_but_counts_all() {
        let text = (0..600)
            .map(|i| format!("hit {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (lines, total, truncated) = filter(&text, "hit", "include", false).unwrap();
        assert_eq!(lines.len(), MAX_LINES);
        assert_eq!(total, 600);
        assert!(truncated);
    }
}

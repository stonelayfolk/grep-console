//! The rule model: the persisted configuration, its validation against the
//! host's console-rule contract, the built-in presets and the small helpers
//! the page and the preview share (colours, styles, literal escaping).
//!
//! Validation happens here, once per rule, before anything is sent to
//! `host::set_console_rules`: a single broken rule must never make the whole
//! batch fail and leave the console uncoloured.

use std::collections::HashSet;

use openidea_plugin::ConsoleRule;
use openidea_plugin::host;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::color::Color;

/// Most rules the host accepts (and the plugin stores).
pub const MAX_RULES: usize = 100;
/// Longest pattern, in bytes, the host accepts.
pub const MAX_PATTERN_BYTES: usize = 512;
/// The host matches at most this many characters of a line.
pub const LINE_LIMIT: usize = 2000;
/// Storage key of the configuration.
pub const STORAGE_KEY: &str = "config";

/// Console palette names, in the order the page shows them.
pub const COLORS: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright-black",
    "bright-red",
    "bright-green",
    "bright-yellow",
    "bright-blue",
    "bright-magenta",
    "bright-cyan",
    "bright-white",
];

/// Text styles, in the order the page shows them.
pub const STYLES: [&str; 5] = ["bold", "italic", "underline", "strikethrough", "dim"];

/// The palette name of an index.
pub fn color_name(index: u8) -> &'static str {
    COLORS.get(index as usize).copied().unwrap_or("white")
}

/// Bit of a style name; unknown names are ignored, as the host does.
pub fn style_bit(name: &str) -> u8 {
    match name {
        "bold" => 1,
        "italic" => 2,
        "underline" => 4,
        "strikethrough" => 8,
        "dim" => 16,
        _ => 0,
    }
}

/// The style bits of a rule's style list.
pub fn style_mask(names: &[String]) -> u8 {
    names.iter().map(|n| style_bit(n)).fold(0, |a, b| a | b)
}

/// The style names of a bit mask, in [`STYLES`] order.
pub fn style_names(mask: u8) -> Vec<&'static str> {
    STYLES
        .iter()
        .copied()
        .filter(|n| mask & style_bit(n) != 0)
        .collect()
}

/// One console highlight rule, as the page edits it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub ignore_case: bool,
    // Missing field (older configs) defaults to whole-line; an explicit
    // `false` is still honoured.
    #[serde(default = "yes")]
    pub whole_line: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub foreground: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    /// Status-bar swatch colour from GrepConsole's third colour column.
    /// Stored and shown in the page; the host API has no status-bar colour,
    /// so this never reaches `set_console_rules`.
    #[serde(default, alias = "status_bar")]
    pub status_bar: Option<String>,
    /// Console swatch colour from GrepConsole's third colour column.
    /// Stored and shown in the page only (no host API field).
    #[serde(default)]
    pub console: Option<String>,
    #[serde(default)]
    pub styles: Vec<String>,
}

impl Rule {
    /// A new, enabled, whole-line rule with a bright-yellow foreground.
    pub fn highlight(id: &str, name: &str, pattern: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            pattern: pattern.to_owned(),
            ignore_case: false,
            whole_line: true,
            enabled: true,
            foreground: Some("#ffff00".to_owned()),
            background: None,
            status_bar: None,
            console: None,
            styles: Vec::new(),
        }
    }

    /// The rule's foreground as a palette index. HEX/RGB values are mapped to
    /// the nearest palette entry; unknown names are dropped as before.
    pub fn fg_index(&self) -> Option<u8> {
        self.foreground
            .as_deref()
            .and_then(Color::parse)
            .map(|c| c.palette_index())
    }

    /// The rule's background as a palette index, with the same colour support.
    pub fn bg_index(&self) -> Option<u8> {
        self.background
            .as_deref()
            .and_then(Color::parse)
            .map(|c| c.palette_index())
    }

    /// A short label for notifications and messages.
    pub fn label(&self) -> String {
        if self.name.trim().is_empty() {
            truncate_chars(&self.pattern, 40)
        } else {
            truncate_chars(self.name.trim(), 40)
        }
    }
}

/// The whole persisted configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: true,
            rules: Vec::new(),
        }
    }
}

/// A rule the page should show an error for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub id: String,
    pub name: String,
    pub error: String,
}

impl Config {
    /// Reads the stored configuration; corrupt or missing data falls back to
    /// the defaults, so a hand-edited value can never leave the panel empty.
    pub fn load() -> Self {
        host::storage::get(STORAGE_KEY)
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str::<Config>(&text).ok())
            .unwrap_or_else(|| {
                // Default to Chinese rule names; the plugin setting is applied
                // by the caller when it rebuilds the config.
                let tag = host::setting_string("language").unwrap_or_else(|| "zh-CN".to_owned());
                default_config(&tag)
            })
            .normalized()
    }

    /// Persists the configuration. An error is returned to the page and the
    /// previous stored value stays untouched.
    pub fn store(&self) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        host::storage::set(STORAGE_KEY, &text).map_err(|e| e.to_string())
    }

    /// Gives every rule an id, drops duplicates and clamps the version.
    pub fn normalized(mut self) -> Self {
        self.version = 1;
        if self.rules.len() > MAX_RULES {
            self.rules.truncate(MAX_RULES);
        }
        let mut seen = HashSet::new();
        for (i, rule) in self.rules.iter_mut().enumerate() {
            let base = if rule.id.trim().is_empty() {
                format!("r{}", i + 1)
            } else {
                rule.id.trim().to_owned()
            };
            let mut id = base.clone();
            let mut n = 2;
            while !seen.insert(id.clone()) {
                id = format!("{base}-{n}");
                n += 1;
            }
            rule.id = id;
        }
        self
    }

    /// Every rule that cannot be sent to the host, with the reason.
    pub fn issues(&self) -> Vec<Issue> {
        self.rules
            .iter()
            .filter_map(|r| {
                check(r).err().map(|error| Issue {
                    id: r.id.clone(),
                    name: r.label(),
                    error,
                })
            })
            .collect()
    }

    /// The rules to hand to the host, in order, plus the skipped ones. A
    /// disabled or invalid rule keeps its place in the stored list.
    pub fn dispatch(&self) -> (Vec<ConsoleRule>, Vec<Issue>) {
        if !self.enabled {
            return (Vec::new(), self.issues());
        }
        let mut sent = Vec::new();
        let mut issues = Vec::new();
        for rule in &self.rules {
            if !rule.enabled {
                continue;
            }
            match check(rule) {
                Ok(()) => sent.push(console_rule(rule)),
                Err(error) => issues.push(Issue {
                    id: rule.id.clone(),
                    name: rule.label(),
                    error,
                }),
            }
        }
        (sent, issues)
    }
}

/// Converts a validated rule to the host's record. The host only accepts
/// palette names, so an exact HEX/RGB colour is mapped to its nearest palette
/// entry before dispatch; this is what makes a configured colour take effect
/// in the console. `status_bar` and `console` have no host field and stay in
/// the stored configuration only.
pub fn console_rule(rule: &Rule) -> ConsoleRule {
    ConsoleRule {
        pattern: rule.pattern.clone(),
        ignore_case: rule.ignore_case,
        foreground: rule
            .foreground
            .as_deref()
            .and_then(Color::parse)
            .map(|c| c.palette_name().to_owned()),
        background: rule
            .background
            .as_deref()
            .and_then(Color::parse)
            .map(|c| c.palette_name().to_owned()),
        styles: rule
            .styles
            .iter()
            .filter(|s| style_bit(s) != 0)
            .cloned()
            .collect(),
        whole_line: rule.whole_line,
        enabled: rule.enabled,
    }
}

/// Checks one rule against the host's contract: a non-empty pattern of at
/// most 512 bytes, inside the Rust/JavaScript shared subset, compiling to a
/// bounded-time regex. The error names what to fix.
pub fn check(rule: &Rule) -> Result<(), String> {
    let pattern = rule.pattern.as_str();
    if pattern.is_empty() {
        return Err("the pattern is empty".into());
    }
    if pattern.len() > MAX_PATTERN_BYTES {
        return Err(format!(
            "the pattern is {} bytes; the limit is {MAX_PATTERN_BYTES}",
            pattern.len()
        ));
    }
    if let Some(problem) = unsupported_syntax(pattern) {
        return Err(problem);
    }
    check_color("foreground", rule.foreground.as_deref())?;
    check_color("background", rule.background.as_deref())?;
    check_color("statusBar", rule.status_bar.as_deref())?;
    check_color("console", rule.console.as_deref())?;
    if nested_repeat(pattern) {
        return Err("a repeated group can backtrack; write the repetition without nesting".into());
    }
    build_regex(pattern, rule.ignore_case)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Rejects a colour value the page cannot interpret. `None` means "no
/// colour", which is always valid; a present value must be a palette name or
/// a HEX/RGB value the [`Color`] parser understands.
fn check_color(field: &str, value: Option<&str>) -> Result<(), String> {
    if let Some(text) = value {
        if Color::parse(text).is_none() {
            return Err(format!(
                "the {field} colour {text:?} is invalid; use #rrggbb or a palette name"
            ));
        }
    }
    Ok(())
}

/// Compiles a pattern the way the host matches a console line: linear-time
/// Rust regex, case folding optional, with a memory ceiling.
pub fn build_regex(pattern: &str, ignore_case: bool) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern)
        .case_insensitive(ignore_case)
        .size_limit(8 << 20)
        .build()
}

/// The constructs the Rust and JavaScript engines do not share. Returns a
/// description of the first one found.
pub fn unsupported_syntax(pattern: &str) -> Option<String> {
    if pattern.contains("&&") {
        return Some("character class intersection is not available here".into());
    }
    if pattern.contains("~~") {
        return Some("character class union is not available here".into());
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    let mut in_class = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            if let Some(next) = chars.get(i + 1).copied() {
                if matches!(next, 'p' | 'P') {
                    return Some("Unicode property classes are not available here".into());
                }
                if matches!(next, 'A' | 'z' | 'Z') {
                    return Some(format!("\\{next} is not available here"));
                }
                if next.is_ascii_digit() && next != '0' {
                    return Some("backreferences are not available here".into());
                }
            }
            i += 2;
            continue;
        }
        if in_class {
            if c == ']' {
                in_class = false;
            }
            i += 1;
            continue;
        }
        if c == '[' {
            if chars.get(i + 1) == Some(&'[') && chars.get(i + 2) == Some(&':') {
                return Some("POSIX classes are not available here".into());
            }
            in_class = true;
            i += 1;
            continue;
        }
        if c == '(' {
            if chars.get(i + 1) == Some(&'*') {
                return Some("backtracking control verbs are not available here".into());
            }
            if chars.get(i + 1) == Some(&'?') {
                match chars.get(i + 2).copied() {
                    Some(':') => {}
                    Some('=') | Some('!') => {
                        return Some("lookaround is not available here".into());
                    }
                    Some('<') => {
                        if matches!(chars.get(i + 3), Some('=') | Some('!')) {
                            return Some("lookaround is not available here".into());
                        }
                        return Some("named groups are not available here".into());
                    }
                    Some('P') => return Some("named groups are not available here".into()),
                    Some('>') | Some('(') | Some('#') => {
                        return Some("this group syntax is not available here".into());
                    }
                    Some(ch) if ch.is_ascii_alphabetic() || ch == '-' => {
                        return Some("inline flags are not available here; use Ignore case".into());
                    }
                    _ => return Some("this group syntax is not available here".into()),
                }
            }
            i += 1;
            continue;
        }
        i += 1;
    }
    None
}

/// Whether a quantifier is applied to a group that itself repeats without
/// bound: `(a+)+`, `(\w*\d)*`. The host refuses those; catching them here
/// keeps the whole batch valid.
pub fn nested_repeat(pattern: &str) -> bool {
    let chars: Vec<char> = pattern.chars().collect();
    // One flag per open group: does it contain an unbounded quantifier?
    let mut stack: Vec<bool> = vec![false];
    let mut i = 0;
    let mut in_class = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 2;
            continue;
        }
        if in_class {
            if c == ']' {
                in_class = false;
            }
            i += 1;
            continue;
        }
        match c {
            '[' => {
                in_class = true;
                i += 1;
            }
            '(' => {
                stack.push(false);
                i += 1;
            }
            ')' => {
                let inner = stack.pop().unwrap_or(false);
                if inner && next_is_unbounded(&chars, i + 1) {
                    return true;
                }
                i += 1;
            }
            '*' | '+' => {
                if let Some(top) = stack.last_mut() {
                    *top = true;
                }
                i += 1;
            }
            '{' => match chars[i..].iter().position(|c| *c == '}') {
                Some(len) => {
                    let body: String = chars[i + 1..i + len].iter().collect();
                    if body.ends_with(',') {
                        if let Some(top) = stack.last_mut() {
                            *top = true;
                        }
                    }
                    i += len + 1;
                }
                None => i += 1,
            },
            _ => i += 1,
        }
    }
    false
}

fn next_is_unbounded(chars: &[char], at: usize) -> bool {
    match chars.get(at) {
        Some('*') | Some('+') => true,
        Some('{') => match chars[at..].iter().position(|c| *c == '}') {
            Some(len) => chars[at + 1..at + len]
                .iter()
                .collect::<String>()
                .ends_with(','),
            None => false,
        },
        _ => false,
    }
}

/// Escapes `text` so it matches itself: the pattern for a selection.
pub fn escape_literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '^' | '$' | '.' | '|' | '?' | '*' | '+' | '(' | ')' | '[' | ']' | '{' | '}'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A literal pattern for the first non-blank line of `text`, at most 120
/// characters so the escaped form stays well inside 512 bytes.
pub fn literal_pattern(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let capped: String = line.chars().take(120).collect();
    let escaped = escape_literal(&capped);
    if escaped.is_empty() {
        None
    } else {
        Some(escaped)
    }
}

/// A rule name for the highlighted selection: its first characters.
pub fn literal_name(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    truncate_chars(line, 40)
}

/// Cuts `text` to `max` characters, appending an ellipsis when it was longer.
pub fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('\u{2026}');
        out
    }
}

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

/// The rules a fresh install starts with: the usual log levels, exceptions and
/// stack frames.
pub fn default_config(locale: &str) -> Config {
    let zh = locale.starts_with("zh");
    let name = |en: &str, cn: &str| if zh { cn.to_owned() } else { en.to_owned() };
    let rule =
        |id: &str, name: String, pattern: &str, ignore_case: bool, fg: &str, styles: &[&str]| {
            Rule {
                id: id.into(),
                name,
                pattern: pattern.into(),
                ignore_case,
                whole_line: true,
                enabled: true,
                foreground: Some(fg.into()),
                background: None,
                status_bar: None,
                console: None,
                styles: styles.iter().map(|s| (*s).to_owned()).collect(),
            }
        };
    // Default colours mirror GrepConsole's out-of-the-box palette: ERROR is
    // pure red (#ff0000), WARN yellow, INFO green, DEBUG cyan, TRACE grey.
    // HEX values are stored as configured; the host sees their nearest
    // palette equivalent.
    Config {
        version: 1,
        enabled: true,
        rules: vec![
            rule(
                "r1",
                name("Errors", "\u{9519}\u{8bef}"),
                r"\b(ERROR|SEVERE|FATAL)\b",
                true,
                "#ff0000",
                &["bold"],
            ),
            rule(
                "r2",
                name("Warnings", "\u{8b66}\u{544a}"),
                r"\b(WARN|WARNING)\b",
                true,
                "#ffff00",
                &[],
            ),
            rule(
                "r2b",
                name("Info", "信息"),
                r"\bINFO\b",
                true,
                "#00ff00",
                &[],
            ),
            rule(
                "r3",
                name("Debug", "\u{8c03}\u{8bd5}"),
                r"\bDEBUG\b",
                true,
                "#00ffff",
                &["dim"],
            ),
            rule(
                "r4",
                name("Trace", "\u{8ddf}\u{8e2a}"),
                r"\bTRACE\b",
                true,
                "#808080",
                &["dim"],
            ),
            rule(
                "r5",
                name("Exceptions", "\u{5f02}\u{5e38}"),
                r"(Exception|Error)(:|\b)",
                false,
                "#ff00ff",
                &["bold"],
            ),
            rule(
                "r6",
                name("Stack frames", "\u{6808}\u{5e27}"),
                r"^\s+at\s",
                false,
                "#808080",
                &["dim"],
            ),
        ],
    }
}

/// A named group of rules the page can append in one click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub label: String,
    pub rules: Vec<Rule>,
}

/// The built-in presets, with names and labels in the UI language.
pub fn presets(locale: &str) -> Vec<Preset> {
    let zh = locale.starts_with("zh");
    let label = |en: &str, cn: &str| if zh { cn.to_owned() } else { en.to_owned() };
    let rule = |id: String,
                name: String,
                pattern: &str,
                fg: &str,
                bg: Option<&str>,
                whole: bool,
                styles: &[&str]| Rule {
        id,
        name,
        pattern: pattern.into(),
        ignore_case: true,
        whole_line: whole,
        enabled: true,
        foreground: Some(fg.into()),
        background: bg.map(str::to_owned),
        status_bar: None,
        console: None,
        styles: styles.iter().map(|s| (*s).to_owned()).collect(),
    };
    vec![
        Preset {
            name: "levels",
            label: label("Log levels", "\u{65e5}\u{5fd7}\u{7ea7}\u{522b}"),
            rules: default_config(locale).rules,
        },
        Preset {
            name: "spring",
            label: label("Spring Boot", "Spring Boot"),
            rules: vec![
                rule(
                    "preset-spring-1".into(),
                    label("Startup failure", "\u{542f}\u{52a8}\u{5931}\u{8d25}"),
                    "APPLICATION FAILED TO START",
                    "white",
                    Some("red"),
                    true,
                    &["bold"],
                ),
                rule(
                    "preset-spring-2".into(),
                    label("Started", "\u{542f}\u{52a8}\u{5b8c}\u{6210}"),
                    // Spring Boot: "Started DemoApplication in 3.456 seconds".
                    // Use \S+ / [\d.]+ instead of greedy `.*` so one log line
                    // cannot swallow another and the rule stays in the shared
                    // Rust/JS regex subset (no lookaround/backtracking).
                    r"Started \S+ in [\d.]+ seconds",
                    "bright-green",
                    None,
                    true,
                    &[],
                ),
                rule(
                    "preset-spring-3".into(),
                    label("Tomcat started", "Tomcat \u{542f}\u{52a8}"),
                    // Spring Boot also logs "Tomcat started on port(s): 8080".
                    r"Tomcat started on port",
                    "bright-green",
                    None,
                    true,
                    &[],
                ),
            ],
        },
        Preset {
            name: "sql",
            label: label("SQL (MyBatis)", "SQL (MyBatis)"),
            rules: vec![
                rule(
                    "preset-sql-1".into(),
                    label("Preparing", "\u{9884}\u{7f16}\u{8bd1}"),
                    r"Preparing:",
                    "#0000ff",
                    None,
                    true,
                    &[],
                ),
                rule(
                    "preset-sql-2".into(),
                    label("Parameters", "\u{53c2}\u{6570}"),
                    r"Parameters:",
                    "#0000ff",
                    None,
                    true,
                    &[],
                ),
                rule(
                    "preset-sql-3".into(),
                    label("Result header", "\u{7ed3}\u{679c}\u{8868}\u{5934}"),
                    // MyBatis: "<==      Columns: id, name, …"
                    r"<==\s*Columns:",
                    "#00ffff",
                    None,
                    true,
                    &[],
                ),
            ],
        },
        Preset {
            name: "http",
            label: label("HTTP status", "HTTP \u{72b6}\u{6001}\u{7801}"),
            rules: vec![
                rule(
                    "preset-http-1".into(),
                    label("5xx", "5xx"),
                    r"HTTP/\d(\.\d)? 5\d\d",
                    "bright-red",
                    None,
                    true,
                    &[],
                ),
                rule(
                    "preset-http-2".into(),
                    label("4xx", "4xx"),
                    r"HTTP/\d(\.\d)? 4\d\d",
                    "bright-yellow",
                    None,
                    true,
                    &[],
                ),
                rule(
                    "preset-http-3".into(),
                    label("2xx", "2xx"),
                    r"HTTP/\d(\.\d)? 2\d\d",
                    "bright-green",
                    None,
                    true,
                    &[],
                ),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(pattern: &str) -> Rule {
        Rule {
            pattern: pattern.into(),
            ..Rule::highlight("t", "test", pattern)
        }
    }

    #[test]
    fn all_defaults_and_presets_are_whole_line() {
        let config = default_config("zh-CN");
        for r in &config.rules {
            assert!(r.whole_line, "default {} should be whole-line", r.name);
        }
        for preset in presets("zh-CN") {
            for r in &preset.rules {
                assert!(r.whole_line, "preset {} / {} should be whole-line", preset.name, r.name);
            }
        }
        // A legacy config missing the field also defaults to whole-line.
        let legacy: Rule = serde_json::from_str(r#"{"id":"x","pattern":"x"}"#).unwrap();
        assert!(legacy.whole_line, "missing wholeLine should default to true");
        // An explicit false is still honoured.
        let explicit: Rule = serde_json::from_str(r#"{"id":"x","pattern":"x","wholeLine":false}"#).unwrap();
        assert!(!explicit.whole_line);
    }

    #[test]
    fn defaults_are_valid_and_styled() {
        let config = default_config("en");
        assert_eq!(config.rules.len(), 7);
        for r in &config.rules {
            assert!(check(r).is_ok(), "{}: {:?}", r.pattern, check(r));
        }
        // Defaults are stored as exact HEX (the GrepConsole palette), and
        // dispatch maps #ff0000 to the nearest host palette name.
        assert_eq!(config.rules[0].foreground.as_deref(), Some("#ff0000"));
        assert_eq!(config.rules[0].styles, vec!["bold"]);
        let (sent, issues) = config.dispatch();
        assert_eq!(sent.len(), 7);
        assert!(issues.is_empty());
        assert_eq!(sent[0].foreground.as_deref(), Some("bright-red"));
        assert_eq!(sent[1].foreground.as_deref(), Some("bright-yellow"));
        assert_eq!(sent[2].foreground.as_deref(), Some("bright-green"), "INFO rule");
        assert_eq!(sent[3].foreground.as_deref(), Some("bright-cyan"), "DEBUG rule");
    }

    #[test]
    fn broken_and_unsupported_patterns_are_reported() {
        assert!(check(&rule("(unclosed")).is_err());
        assert!(check(&rule("")).is_err());
        assert!(check(&rule(r"(?=look)")).is_err());
        assert!(check(&rule(r"(?<name>a)")).is_err());
        assert!(check(&rule(r"\1")).is_err());
        assert!(check(&rule(r"\p{Greek}")).is_err());
        assert!(check(&rule(r"[[:alpha:]]")).is_err());
        assert!(check(&rule("(?i)error")).is_err());
        assert!(check(&rule(r"[a&&b]")).is_err());
        assert!(check(&rule(r"[a~~b]")).is_err());
        assert!(check(&rule(r"\pL")).is_err());
        assert!(check(&rule("(a+)+")).is_err());
        assert!(check(&rule(r"(?:ab)+")).is_ok());
        assert!(check(&rule(r"\d+\.\d+")).is_ok());
        assert!(check(&rule(r".*ERROR.*")).is_ok());
    }

    #[test]
    fn long_patterns_are_rejected() {
        let long = "a".repeat(MAX_PATTERN_BYTES + 1);
        let err = check(&rule(&long)).unwrap_err();
        assert!(err.contains("513"), "{err}");
    }

    #[test]
    fn escaped_literals_match_only_themselves() {
        for text in ["x (a+b) [c]", r"path\to\file.log", "a.b*c?d", "{1,2}|^$"] {
            let pattern = literal_pattern(text).unwrap();
            let re = build_regex(&pattern, false).unwrap();
            assert!(re.is_match(text), "{pattern} should match {text}");
            assert_eq!(re.find(text).unwrap().as_str(), text.trim(), "{pattern}");
        }
    }

    #[test]
    fn literal_pattern_skips_blank_lines_and_caps_length() {
        assert_eq!(literal_pattern("   \n\t\n"), None);
        assert_eq!(
            literal_pattern("\n  hello world  ").as_deref(),
            Some("hello world")
        );
        let long = "x".repeat(300);
        let pattern = literal_pattern(&long).unwrap();
        assert!(pattern.len() <= 512 && pattern.chars().all(|c| c == 'x'));
    }

    #[test]
    fn normalization_fills_and_dedupes_ids() {
        let config = Config {
            version: 7,
            enabled: true,
            rules: vec![
                Rule::default(),
                Rule {
                    id: "r1".into(),
                    ..Rule::default()
                },
                Rule {
                    id: "r1".into(),
                    ..Rule::default()
                },
            ],
        }
        .normalized();
        assert_eq!(config.version, 1);
        let ids: Vec<&str> = config.rules.iter().map(|r| r.id.as_str()).collect();
        let oversized = Config {
            rules: vec![Rule::default(); MAX_RULES + 5],
            ..Config::default()
        }
        .normalized();
        assert_eq!(oversized.rules.len(), MAX_RULES);
        assert_eq!(ids, vec!["r1", "r1-2", "r1-3"]);
    }

    #[test]
    fn spring_started_preset_matches_real_logs_and_is_valid() {
        let presets = presets("zh-CN");
        let spring = presets.iter().find(|p| p.name == "spring").unwrap();
        let started = &spring.rules[1];
        assert!(check(started).is_ok(), "preset rule must be valid: {:?}", check(started));
        let re = build_regex(&started.pattern, started.ignore_case).unwrap();
        // Spring Boot 2.x and 3.x formats, with the trailing parenthetical.
        assert!(re.is_match("2026-11-30 09:12:47 INFO 21844 --- [main] c.e.demo.OrderApplication : Started OrderApplication in 3.456 seconds"));
        assert!(re.is_match("Started DemoApplication in 1.234 seconds (process running for 2.1)"));
        assert!(!re.is_match("Starting DemoApplication in 1 second"));
        let tomcat = &spring.rules[2];
        assert!(check(tomcat).is_ok());
        assert!(build_regex(&tomcat.pattern, true).unwrap().is_match("Tomcat started on port(s): 8080 (http)"));
    }

    #[test]
    fn default_info_and_sql_header_rules_match_real_logs() {
        let config = default_config("zh-CN");
        let info = config.rules.iter().find(|r| r.id == "r2b").unwrap();
        assert_eq!(info.foreground.as_deref(), Some("#00ff00"));
        assert!(build_regex(&info.pattern, info.ignore_case).unwrap().is_match("2026-11-30 INFO 18420 : hello"));
        let all_presets = presets("zh-CN");
        let sql_preset = all_presets.iter().find(|p| p.name == "sql").unwrap();
        let header = sql_preset.rules.iter().find(|r| r.id == "preset-sql-3").unwrap();
        assert_eq!(header.foreground.as_deref(), Some("#00ffff"));
        let re = build_regex(&header.pattern, header.ignore_case).unwrap();
        assert!(re.is_match("<==    Columns: m04_month_sale_plan_item_id, m04_month_sale_plan_id"));
        assert!(!re.is_match("<==        Row: 24a0cb233a3dd4ea941bcf871c3d, 114201a761"));
        assert!(!re.is_match("<==      Total: 1"));
    }

    #[test]
    fn sql_preset_colours_and_whole_line() {
        let all = presets("zh-CN");
        let sql = all.iter().find(|p| p.name == "sql").unwrap();
        assert_eq!(sql.rules.len(), 3);
        assert_eq!(sql.rules[0].foreground.as_deref(), Some("#0000ff"));
        assert_eq!(sql.rules[1].foreground.as_deref(), Some("#0000ff"));
        assert_eq!(sql.rules[2].foreground.as_deref(), Some("#00ffff"));
        for r in &sql.rules {
            assert!(r.whole_line, "{} should be whole-line", r.name);
            assert!(check(r).is_ok(), "{}: {:?}", r.name, check(r));
        }
    }

    #[test]
    fn presets_add_the_expected_colours() {
        let presets = presets("en");
        let spring = presets.iter().find(|p| p.name == "spring").unwrap();
        assert_eq!(spring.rules.len(), 3);
        assert_eq!(spring.rules[0].background.as_deref(), Some("red"));
        assert!(spring.rules[0].whole_line);
        assert_eq!(spring.rules[1].foreground.as_deref(), Some("bright-green"));
        assert_eq!(spring.rules[1].pattern, r"Started \S+ in [\d.]+ seconds");
        assert_eq!(spring.rules[2].pattern, "Tomcat started on port");
        let http = presets.iter().find(|p| p.name == "http").unwrap();
        assert_eq!(http.rules.len(), 3);
        assert!(http.rules.iter().all(|r| check(r).is_ok()));
    }

    #[test]
    fn unknown_colours_and_styles_are_dropped_on_dispatch() {
        let mut r = rule("x");
        r.foreground = Some("chartreuse".into());
        r.background = Some("bright-blue".into());
        r.styles = vec!["blink".into(), "bold".into()];
        let sent = console_rule(&r);
        assert_eq!(sent.foreground, None);
        assert_eq!(sent.background.as_deref(), Some("bright-blue"));
        assert_eq!(sent.styles, vec!["bold"]);
    }

    #[test]
    fn hex_colours_are_valid_and_map_to_palette_on_dispatch() {
        let mut r = rule("ERROR");
        r.foreground = Some("#ff0000".into());
        r.background = Some("#000080".into());
        assert!(check(&r).is_ok(), "{}", check(&r).unwrap_err());
        let sent = console_rule(&r);
        assert_eq!(sent.foreground.as_deref(), Some("bright-red"));
        assert_eq!(sent.background.as_deref(), Some("blue"));
        // The preview resolves the same palette slot.
        assert_eq!(r.fg_index(), Some(9));
        assert_eq!(r.bg_index(), Some(4));
    }

    #[test]
    fn short_hex_and_rgb_function_are_accepted() {
        let mut r = rule("x");
        r.foreground = Some("#0f0".into());
        assert!(check(&r).is_ok());
        assert_eq!(console_rule(&r).foreground.as_deref(), Some("bright-green"));
        r.foreground = Some("rgb(0, 0, 255)".into());
        assert!(check(&r).is_ok());
        assert_eq!(console_rule(&r).foreground.as_deref(), Some("bright-blue"));
    }

    #[test]
    fn invalid_colour_on_any_field_is_reported() {
        for field in ["foreground", "background", "statusBar", "console"] {
            let mut r = rule("x");
            match field {
                "foreground" => r.foreground = Some("nope".into()),
                "background" => r.background = Some("#12345".into()),
                "statusBar" => r.status_bar = Some("bogus".into()),
                _ => r.console = Some("rgb(1,2)".into()),
            }
            let err = check(&r).unwrap_err();
            assert!(err.contains(field), "{field}: {err}");
        }
    }

    #[test]
    fn status_bar_and_console_colours_round_trip_without_reaching_host() {
        let mut r = rule("x");
        r.status_bar = Some("#ff0000".into());
        r.console = Some("#00ff00".into());
        assert!(check(&r).is_ok());
        let json = serde_json::to_string(&r).unwrap();
        let back: Rule = serde_json::from_str(&json).unwrap();
        assert_eq!(back.status_bar.as_deref(), Some("#ff0000"));
        assert_eq!(back.console.as_deref(), Some("#00ff00"));
        // Host record has no such fields; only the real foreground/background
        // are dispatched, statusBar/console stay in storage.
        let sent = console_rule(&r);
        assert_eq!(sent.foreground.as_deref(), Some("bright-yellow"));
        assert_eq!(sent.background, None);
    }

    #[test]
    fn legacy_palette_names_still_work_after_adding_hex() {
        let mut r = rule("x");
        r.foreground = Some("bright-cyan".into());
        assert!(check(&r).is_ok());
        assert_eq!(console_rule(&r).foreground.as_deref(), Some("bright-cyan"));
        assert_eq!(r.fg_index(), Some(14));
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains("bright-cyan"), "{json}");
    }
}


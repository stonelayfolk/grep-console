//! Grep Console for OpenIDEA.
//!
//! The plugin owns a list of regex rules and hands them to
//! `host::set_console_rules`, so the IDE colours the Run and Debug consoles
//! (API 1.12). It never sees the console: rules are edited in this tool
//! window, and the Filter page works on pasted or selected text instead of
//! live output.
//!
//! The page is a single HTML fragment; it talks to the plugin with
//! `openidea.postMessage` / `openidea.onMessage` and keeps its own state.

mod color;
mod preview;
mod rules;

use openidea_plugin::host;
use openidea_plugin::views::{Body, Button, View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    ConsoleRule, Error, Invocation, LogLevel, Plugin, StatusItem, register_plugin,
};
use serde_json::{Value, json};

use rules::{Config, Issue, MAX_PATTERN_BYTES, MAX_RULES};

pub const VIEW: &str = "grep-console";
/// Most text accepted for one preview or filter request.
const MAX_TEXT: usize = 1 << 20;
/// How often an `invalid` from the host is answered by dropping that rule.
const MAX_DROPS: usize = 3;
const PAGE: &str = include_str!("page.html");
/// WeChat donation QR, inlined as a data URI: the view is a sandboxed HTML
/// frame with no resource directory, so an external image cannot be loaded.
const DONATE_JPEG: &str = include_str!("donate_data.txt");

/// The plugin state: the last stored rules plus what the host last accepted.
pub struct GrepConsole {
    config: Config,
    applied: usize,
    issues: Vec<Issue>,
    last_error: Option<String>,
}

impl Default for GrepConsole {
    fn default() -> Self {
        Self {
            config: Config::default(),
            applied: 0,
            issues: Vec::new(),
            last_error: None,
        }
    }
}

/// Interface locale: the plugin setting wins, and the default is Chinese.
/// The IDE locale is only a fallback for the rare case of a stored bad value.
fn locale() -> String {
    match host::setting_string("language").as_deref() {
        Some("en") => "en".to_owned(),
        Some("zh-CN") | None => "zh-CN".to_owned(),
        Some(other) => {
            if other.to_ascii_lowercase().starts_with("zh") {
                "zh-CN".to_owned()
            } else {
                "en".to_owned()
            }
        }
    }
}

fn zh() -> bool {
    locale().starts_with("zh")
}

fn t(en: &str, cn: &str) -> String {
    if zh() { cn.to_owned() } else { en.to_owned() }
}

fn post(message: &Value) -> Result<(), Error> {
    host::post_view_message(VIEW, &message.to_string())
}

/// The index the host names in an `invalid` message ("console rule 3: ...").
fn rule_index(message: &str) -> Option<usize> {
    let rest = message.split("console rule ").nth(1)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Sends the list, dropping a rule the host still rejects (at most three
/// times) so one bad entry cannot uncolour every console. Returns the number
/// applied and the last rejection, if rules were dropped.
fn send_rules(mut list: Vec<ConsoleRule>) -> Result<(usize, Option<String>), String> {
    let mut last = None;
    for _ in 0..MAX_DROPS {
        match host::set_console_rules(&list) {
            Ok(()) => return Ok((list.len(), last)),
            Err(Error::Invalid(message)) => match rule_index(&message) {
                Some(i) if i < list.len() => {
                    list.remove(i);
                    last = Some(message);
                }
                _ => return Err(message),
            },
            Err(e) => return Err(e.to_string()),
        }
    }
    match host::set_console_rules(&list) {
        Ok(()) => Ok((list.len(), last)),
        Err(e) => Err(e.to_string()),
    }
}

impl GrepConsole {
    /// Validates, stores, re-sends and refreshes the status bar.
    fn apply(&mut self) -> Result<(), String> {
        self.config.store()?;
        self.resend();
        Ok(())
    }

    /// Re-sends the rules and updates the status item; never fails the caller,
    /// because a console without colours must not break a command.
    fn resend(&mut self) {
        let (list, mut issues) = self.config.dispatch();
        match send_rules(list) {
            Ok((count, dropped)) => {
                self.applied = count;
                if let Some(error) = dropped {
                    issues.push(Issue {
                        id: String::new(),
                        name: t("host", "\u{5bbf}\u{4e3b}"),
                        error,
                    });
                }
                self.last_error = None;
            }
            Err(error) => {
                self.applied = 0;
                self.last_error = Some(error.clone());
                host::log(LogLevel::Warn, &format!("grep-console: {error}"));
            }
        }
        self.issues = issues;
        self.update_status();
    }

    /// The status bar shows the active rule count and opens the panel.
    fn update_status(&self) {
        let count = if self.config.enabled { self.applied } else { 0 };
        let text = if self.config.enabled {
            format!("Grep: {count}")
        } else {
            "Grep: off".to_owned()
        };
        let tooltip = if self.config.enabled {
            t(
                &format!(
                    "{count} Grep Console rules highlight Run and Debug console lines. Click to edit them."
                ),
                &format!(
                    "{count} \u{6761} Grep Console \u{89c4}\u{5219}\u{6b63}\u{5728}\u{4e3a}\u{8fd0}\u{884c}/\u{8c03}\u{8bd5}\u{63a7}\u{5236}\u{53f0}\u{4e0a}\u{8272}\u{ff0c}\u{70b9}\u{51fb}\u{7f16}\u{8f91}\u{3002}"
                ),
            )
        } else {
            t(
                "Grep Console highlighting is off. Click to edit the rules.",
                "Grep Console \u{9ad8}\u{4eae}\u{5df2}\u{5173}\u{95ed}\u{ff0c}\u{70b9}\u{51fb}\u{7f16}\u{8f91}\u{89c4}\u{5219}\u{3002}",
            )
        };
        host::set_status_item(
            "rules",
            &StatusItem {
                text,
                tooltip: Some(tooltip),
                command: Some("open".to_owned()),
            },
        );
    }

    /// The `state` reply the page renders.
    fn state_message(&self, seq: Option<u64>) -> Value {
        let locale = locale();
        let presets: Vec<Value> = rules::presets(&locale)
            .iter()
            .map(|p| json!({ "name": p.name, "label": p.label, "rules": p.rules }))
            .collect();
        let errors: Vec<Value> = self
            .issues
            .iter()
            .map(|i| json!({ "id": i.id, "name": i.name, "error": i.error }))
            .collect();
        let palette_rgb: Vec<String> = color::PALETTE_RGB
            .iter()
            .map(|&(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"))
            .collect();
        json!({
            "op": "state",
            "seq": seq.unwrap_or(0),
            "state": self.config,
            "locale": locale,
            "presets": presets,
            "palette": rules::COLORS,
            "paletteRgb": palette_rgb,
            "styles": rules::STYLES,
            "errors": errors,
            "applied": self.applied,
            "error": self.last_error,
        })
    }

    fn post_state(&self, seq: Option<u64>) {
        let _ = post(&self.state_message(seq));
    }

    fn notify(&self, body: &str) {
        host::notify(
            openidea_plugin::NotificationLevel::Info,
            "Grep Console",
            body,
        );
    }

    /// A fresh id that does not collide with the stored rules.
    fn next_id(&self, prefix: &str) -> String {
        let mut n = 1;
        loop {
            let id = format!("{prefix}-{n}");
            if !self.config.rules.iter().any(|r| r.id == id) {
                return id;
            }
            n += 1;
        }
    }

    fn save(&mut self, value: Value, seq: Option<u64>) -> Result<(), Error> {
        let Some(state) = value.get("state").cloned() else {
            return post(
                &json!({ "op": "error", "seq": seq.unwrap_or(0), "error": t("The rules are missing.", "\u{7f3a}\u{5c11}\u{89c4}\u{5219}\u{6570}\u{636e}\u{3002}") }),
            );
        };
        let mut config = match serde_json::from_value::<Config>(state) {
            Ok(config) => config,
            Err(e) => {
                return post(
                    &json!({ "op": "error", "seq": seq.unwrap_or(0), "error": e.to_string() }),
                );
            }
        };
        if config.rules.len() > MAX_RULES {
            return post(&json!({
                "op": "error",
                "seq": seq.unwrap_or(0),
                "error": t(
                    &format!("At most {MAX_RULES} rules are allowed; {} were sent.", config.rules.len()),
                    &format!("\u{6700}\u{591a} {MAX_RULES} \u{6761}\u{89c4}\u{5219}\u{ff0c}\u{6536}\u{5230} {} \u{6761}\u{3002}", config.rules.len()),
                ),
            }));
        }
        if let Some(rule) = config
            .rules
            .iter()
            .find(|r| r.pattern.len() > MAX_PATTERN_BYTES)
        {
            return post(&json!({
                "op": "error",
                "seq": seq.unwrap_or(0),
                "error": t(
                    &format!("Rule \"{}\": the pattern is {} bytes; the limit is {MAX_PATTERN_BYTES}.", rule.label(), rule.pattern.len()),
                    &format!("\u{89c4}\u{5219}\u{201c}{}\u{201d}\u{7684}\u{6b63}\u{5219}\u{6709} {} \u{5b57}\u{8282}\u{ff0c}\u{4e0a}\u{9650} {MAX_PATTERN_BYTES}\u{3002}", rule.label(), rule.pattern.len()),
                ),
            }));
        }
        config.version = 1;
        self.config = config;
        if let Err(e) = self.config.store() {
            return post(&json!({ "op": "error", "seq": seq.unwrap_or(0), "error": e }));
        }
        self.resend();
        self.post_state(seq);
        Ok(())
    }

    fn reply_preview(&mut self, value: &Value, seq: Option<u64>) -> Result<(), Error> {
        let text = value.get("text").and_then(Value::as_str).unwrap_or("");
        let (text, clipped) = clip(text, MAX_TEXT);
        let (lines, truncated) = preview::render(&self.config, text);
        let lines: Vec<Value> = lines.iter().map(line_json).collect();
        post(&json!({
            "op": "preview",
            "seq": seq.unwrap_or(0),
            "lines": lines,
            "truncated": truncated || clipped,
            "error": Value::Null,
        }))
    }

    fn reply_filter(&mut self, value: &Value, seq: Option<u64>) -> Result<(), Error> {
        let text = value.get("text").and_then(Value::as_str).unwrap_or("");
        let pattern = value.get("pattern").and_then(Value::as_str).unwrap_or("");
        let mode = value
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("include");
        let ignore_case = value
            .get("ignoreCase")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let (text, clipped) = clip(text, MAX_TEXT);
        let failed = |message: String| {
            post(&json!({
                "op": "filter-result",
                "seq": seq.unwrap_or(0),
                "lines": [],
                "total": 0,
                "truncated": false,
                "error": message,
            }))
        };
        match preview::filter(text, pattern, mode, ignore_case) {
            Ok((lines, total, truncated)) => {
                let lines: Vec<Value> = lines
                    .iter()
                    .map(|l| json!({ "n": l.number, "text": l.text, "spans": l.spans.iter().map(span_json).collect::<Vec<_>>() }))
                    .collect();
                post(&json!({
                    "op": "filter-result",
                    "seq": seq.unwrap_or(0),
                    "lines": lines,
                    "total": total,
                    "truncated": truncated || clipped,
                    "error": Value::Null,
                }))
            }
            Err(message) => failed(message),
        }
    }

    fn reply_selection(&mut self, ctx: &Invocation, seq: Option<u64>) -> Result<(), Error> {
        match selection_text(ctx) {
            Ok(text) => post(&json!({ "op": "selection", "seq": seq.unwrap_or(0), "text": text })),
            Err(e) => post(&json!({
                "op": "selection",
                "seq": seq.unwrap_or(0),
                "text": Value::Null,
                "error": e.to_string(),
            })),
        }
    }

    fn reply_copy(&mut self, value: &Value, seq: Option<u64>) -> Result<(), Error> {
        let text = value.get("text").and_then(Value::as_str).unwrap_or("");
        match host::copy_to_clipboard(text) {
            Ok(()) => post(&json!({ "op": "copied", "seq": seq.unwrap_or(0) })),
            Err(e) => {
                post(&json!({ "op": "error", "seq": seq.unwrap_or(0), "error": e.to_string() }))
            }
        }
    }

    /// Replaces every rule with the built-in defaults, stores them and
    /// re-sends them. Shared by the command and the page's Reset dialog.
    fn restore_defaults(&mut self, seq: Option<u64>) {
        self.config = rules::default_config(&locale()).normalized();
        if let Err(e) = self.config.store() {
            host::log(
                LogLevel::Warn,
                &format!("grep-console: could not store: {e}"),
            );
        }
        self.resend();
        self.post_state(seq);
        self.notify(&t(
            "Default rules restored.",
            "\u{5df2}\u{6062}\u{590d}\u{9ed8}\u{8ba4}\u{89c4}\u{5219}\u{3002}",
        ));
    }

    fn apply_preset(&mut self, value: &Value, seq: Option<u64>) -> Result<(), Error> {
        let name = value.get("name").and_then(Value::as_str).unwrap_or("");
        let locale = locale();
        let Some(preset) = rules::presets(&locale).into_iter().find(|p| p.name == name) else {
            return post(&json!({
                "op": "error",
                "seq": seq.unwrap_or(0),
                "error": t(&format!("Unknown preset \"{name}\"."), &format!("\u{672a}\u{77e5}\u{9884}\u{8bbe}\u{201c}{name}\u{201d}\u{3002}")),
            }));
        };
        if self.config.rules.len() + preset.rules.len() > MAX_RULES {
            return post(&json!({
                "op": "error",
                "seq": seq.unwrap_or(0),
                "error": t(
                    &format!("The preset does not fit: at most {MAX_RULES} rules are allowed."),
                    &format!("\u{9884}\u{8bbe}\u{65e0}\u{6cd5}\u{6dfb}\u{52a0}\u{ff1a}\u{6700}\u{591a} {MAX_RULES} \u{6761}\u{89c4}\u{5219}\u{3002}"),
                ),
            }));
        }
        let mut added = 0;
        for mut rule in preset.rules {
            rule.id = self.next_id("preset");
            self.config.rules.push(rule);
            added += 1;
        }
        if let Err(e) = self.config.store() {
            return post(&json!({ "op": "error", "seq": seq.unwrap_or(0), "error": e }));
        }
        self.resend();
        self.post_state(seq);
        self.notify(&t(
            &format!("Added {added} rules from \"{}\".", preset.label),
            &format!("\u{5df2}\u{6dfb}\u{52a0}\u{201c}{}\u{201d}\u{7684} {added} \u{6761}\u{89c4}\u{5219}\u{3002}", preset.label),
        ));
        Ok(())
    }
}

/// Cuts `text` to `max` bytes without splitting a character.
fn clip(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut cut = max;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    (&text[..cut], true)
}

fn line_json(line: &preview::Line) -> Value {
    json!({
        "text": line.text,
        "spans": line.spans.iter().map(span_json).collect::<Vec<_>>(),
        "whole": line.whole.map(|s| json!({
            "fg": s.fg.map(rules::color_name),
            "bg": s.bg.map(rules::color_name),
            "styles": rules::style_names(s.styles),
        })),
    })
}

fn span_json(span: &preview::Span) -> Value {
    json!({
        "s": span.s,
        "e": span.e,
        "fg": span.style.fg.map(rules::color_name),
        "bg": span.style.bg.map(rules::color_name),
        "styles": rules::style_names(span.style.styles),
    })
}

/// The focused editor's first non-empty selection, else its caret line.
fn selection_text(ctx: &Invocation) -> Result<String, Error> {
    let editor = ctx.editor().ok_or_else(|| {
        Error::Invalid(t(
            "Focus an editor first.",
            "\u{8bf7}\u{5148}\u{805a}\u{7126}\u{4e00}\u{4e2a}\u{7f16}\u{8f91}\u{5668}\u{3002}",
        ))
    })?;
    let doc = editor.document()?;
    let selections = editor.selections()?;
    for range in &selections {
        if let Some(text) = doc.text_in(*range) {
            if !text.trim().is_empty() {
                return Ok(text.to_owned());
            }
        }
    }
    if let Some(first) = selections.first() {
        let line = doc
            .text
            .split('\n')
            .nth(first.start.line as usize)
            .unwrap_or("");
        return Ok(line.strip_suffix('\r').unwrap_or(line).to_owned());
    }
    Err(Error::Invalid(t(
        "Select some text or place the caret in a line.",
        "\u{8bf7}\u{9009}\u{4e2d}\u{6587}\u{672c}\u{6216}\u{5c06}\u{5149}\u{6807}\u{653e}\u{5728}\u{4e00}\u{884c}\u{4e0a}\u{3002}",
    )))
}

impl Plugin for GrepConsole {
    fn activate(&mut self, _ctx: &openidea_plugin::Context) -> Result<(), Error> {
        self.config = Config::load();
        self.resend();
        host::log(
            LogLevel::Info,
            &format!(
                "grep-console: {} rules active",
                if self.config.enabled { self.applied } else { 0 }
            ),
        );
        Ok(())
    }

    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        match id {
            "open" => {
                host::reveal_view(VIEW)?;
                Ok(None)
            }
            "toggle" => {
                self.config.enabled = !self.config.enabled;
                if let Err(e) = self.config.store() {
                    host::log(
                        LogLevel::Warn,
                        &format!("grep-console: could not store: {e}"),
                    );
                }
                self.resend();
                self.post_state(None);
                self.notify(&if self.config.enabled {
                    t(
                        "Highlighting is on.",
                        "\u{9ad8}\u{4eae}\u{5df2}\u{5f00}\u{542f}\u{3002}",
                    )
                } else {
                    t(
                        "Highlighting is off.",
                        "\u{9ad8}\u{4eae}\u{5df2}\u{5173}\u{95ed}\u{3002}",
                    )
                });
                Ok(None)
            }
            "highlight-selection" => {
                let text = selection_text(ctx)?;
                let Some(pattern) = rules::literal_pattern(&text) else {
                    return Err(Error::Invalid(t(
                        "The selection is blank.",
                        "\u{9009}\u{4e2d}\u{7684}\u{6587}\u{672c}\u{4e3a}\u{7a7a}\u{3002}",
                    )));
                };
                if self.config.rules.len() >= MAX_RULES {
                    return Err(Error::Invalid(t(
                        &format!("At most {MAX_RULES} rules are allowed; delete one first."),
                        &format!(
                            "\u{6700}\u{591a} {MAX_RULES} \u{6761}\u{89c4}\u{5219}\u{ff0c}\u{8bf7}\u{5148}\u{5220}\u{9664}\u{4e00}\u{6761}\u{3002}"
                        ),
                    )));
                }
                let name = rules::literal_name(&text);
                let id = self.next_id("sel");
                self.config
                    .rules
                    .push(rules::Rule::highlight(&id, &name, &pattern));
                self.config.enabled = true;
                let _ = self.apply();
                self.post_state(None);
                self.notify(&t(
                    &format!("Highlighting \"{}\".", rules::truncate_chars(&name, 40)),
                    &format!(
                        "\u{5df2}\u{9ad8}\u{4eae}\u{201c}{}\u{201d}\u{3002}",
                        rules::truncate_chars(&name, 40)
                    ),
                ));
                host::reveal_view(VIEW)?;
                Ok(None)
            }
            "reset" => {
                self.restore_defaults(None);
                Ok(None)
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }
}

impl Views for GrepConsole {
    fn render(
        &mut self,
        view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.to_owned()));
        }
        // The page paints at once from this snapshot, then asks for `ready`.
        let start = self.state_message(None).to_string().replace('<', "\\u003c");
        let page = PAGE
            .replacen("\"__START__\"", &start, 1)
            .replacen("__DONATE__", DONATE_JPEG, 1);
        let label = t("Use Selection", "\u{4f7f}\u{7528}\u{9009}\u{533a}");
        Ok(View::new(Body::Html(page)).button(Button::new("selection", &label).icon("text")))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.to_owned()));
        }
        match event {
            ViewEvent::Button(button) if button == "selection" => self.reply_selection(ctx, None),
            ViewEvent::Message(text) => {
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    // Garbage from the page: ignore it, as the host does.
                    return Ok(());
                };
                let seq = value.get("seq").and_then(Value::as_u64);
                match value.get("op").and_then(Value::as_str) {
                    Some("ready") => {
                        self.post_state(seq);
                        Ok(())
                    }
                    Some("save") => self.save(value, seq),
                    Some("preview") => self.reply_preview(&value, seq),
                    Some("filter") => self.reply_filter(&value, seq),
                    Some("selection") => self.reply_selection(ctx, seq),
                    Some("copy") => self.reply_copy(&value, seq),
                    Some("preset") => self.apply_preset(&value, seq),
                    Some("reset") => {
                        self.restore_defaults(seq);
                        Ok(())
                    }
                    _ => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }
}

register_plugin!(GrepConsole, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::Context;
    use openidea_plugin::mock::MockHost;

    fn plugin(host: &MockHost) -> GrepConsole {
        let mut plugin = GrepConsole::default();
        plugin.activate(&Context::default()).unwrap();
        let _ = host;
        plugin
    }

    fn message(plugin: &mut GrepConsole, host: &MockHost, value: Value) {
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(value.to_string()),
                &host.invocation(),
            )
            .unwrap();
    }

    fn last_reply(host: &MockHost) -> Value {
        let (view, text) = host.view_messages().pop().expect("a reply");
        assert_eq!(view, VIEW);
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn activation_sends_the_default_rules() {
        let host = MockHost::install();
        let plugin = plugin(&host);
        assert_eq!(plugin.applied, 7);
        let rules = host.console_rules();
        assert_eq!(rules.len(), 7);
        assert_eq!(rules[0].pattern, r"\b(ERROR|SEVERE|FATAL)\b");
        assert_eq!(rules[0].foreground.as_deref(), Some("bright-red"));
        assert!(rules[0].ignore_case && rules[0].enabled);
        assert_eq!(host.status_items()["rules"].text, "Grep: 7");
    }

    #[test]
    fn invalid_rules_are_skipped_but_stored() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        let mut config = p.config.clone();
        config.rules.push(rules::Rule {
            id: "bad".into(),
            name: "bad".into(),
            pattern: "(unclosed".into(),
            enabled: true,
            ..rules::Rule::default()
        });
        message(
            &mut p,
            &host,
            json!({ "op": "save", "state": config, "seq": 4 }),
        );
        let reply = last_reply(&host);
        assert_eq!(reply["seq"], 4);
        assert_eq!(reply["applied"], 7);
        assert_eq!(reply["errors"].as_array().unwrap().len(), 1);
        assert!(
            host.console_rules()
                .iter()
                .all(|r| r.pattern != "(unclosed")
        );
        // Still stored, so the user can repair it in the panel.
        let stored: Config = serde_json::from_str(&host.storage()["config"]).unwrap();
        assert!(stored.rules.iter().any(|r| r.id == "bad"));
    }

    #[test]
    fn too_many_rules_and_long_patterns_fail_the_save() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        let base = rules::Rule {
            pattern: "x".into(),
            enabled: true,
            ..rules::Rule::default()
        };
        let many: Vec<rules::Rule> = (0..101)
            .map(|i| rules::Rule {
                id: format!("r{i}"),
                ..base.clone()
            })
            .collect();
        let config = Config {
            version: 1,
            enabled: true,
            rules: many,
        };
        message(
            &mut p,
            &host,
            json!({ "op": "save", "state": config, "seq": 2 }),
        );
        let reply = last_reply(&host);
        assert_eq!(reply["op"], "error");
        assert!(reply["error"].as_str().unwrap().contains("100"));

        let long = Config {
            version: 1,
            enabled: true,
            rules: vec![rules::Rule {
                id: "l".into(),
                pattern: "a".repeat(600),
                enabled: true,
                ..rules::Rule::default()
            }],
        };
        message(
            &mut p,
            &host,
            json!({ "op": "save", "state": long, "seq": 3 }),
        );
        let reply = last_reply(&host);
        assert_eq!(reply["op"], "error");
        assert!(reply["error"].as_str().unwrap().contains("512"));
        assert_eq!(host.console_rules().len(), 7, "the old list stays");
    }

    #[test]
    fn toggling_off_clears_the_console_rules() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        p.run_command("toggle", &host.invocation(), None).unwrap();
        assert!(host.console_rules().is_empty());
        assert_eq!(host.status_items()["rules"].text, "Grep: off");
        p.run_command("toggle", &host.invocation(), None).unwrap();
        assert_eq!(host.console_rules().len(), 7);
        assert_eq!(host.status_items()["rules"].text, "Grep: 7");
    }

    #[test]
    fn highlight_selection_escapes_the_text_and_applies_it() {
        let host = MockHost::install().with_capabilities(&["storage", "editor.read", "clipboard"]);
        host.open_editor(
            "/p/app.log",
            "plaintext",
            "x (a+b) [c]\nsecond",
            &[(0, 0, 0, 12)],
        );
        let mut p = plugin(&host);
        p.run_command("highlight-selection", &host.invocation(), None)
            .unwrap();

        let rules = host.console_rules();
        assert_eq!(rules.len(), 8);
        let added = rules.last().unwrap();
        assert_eq!(added.pattern, r"x \(a\+b\) \[c\]");
        assert_eq!(added.foreground.as_deref(), Some("bright-yellow"));
        assert!(added.enabled && added.whole_line, "new rules default to whole-line");
        let re = regex::Regex::new(&added.pattern).unwrap();
        assert_eq!(re.find("x (a+b) [c]").unwrap().as_str(), "x (a+b) [c]");

        // Without a selection the caret's line is used; backslashes and dots
        // are escaped too.
        host.open_editor(
            "/p/app.log",
            "plaintext",
            "first\nC:\\logs\\a.b",
            &[(1, 0, 1, 0)],
        );
        p.run_command("highlight-selection", &host.invocation(), None)
            .unwrap();
        assert_eq!(host.console_rules().len(), 9);
        let sent = host.console_rules();
        let line = sent.last().unwrap().pattern.clone();
        assert_eq!(line, r"C:\\logs\\a\.b");
        let re = regex::Regex::new(&line).unwrap();
        assert_eq!(re.find(r"C:\logs\a.b").unwrap().as_str(), r"C:\logs\a.b");
    }

    #[test]
    fn storage_round_trips_and_corruption_falls_back() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        p.run_command("toggle", &host.invocation(), None).unwrap();
        let mut again = GrepConsole::default();
        again.activate(&Context::default()).unwrap();
        assert!(!again.config.enabled);
        assert!(
            host.console_rules().is_empty(),
            "the disabled state is loaded"
        );

        host::storage::set(rules::STORAGE_KEY, "{oops").unwrap();
        let mut third = GrepConsole::default();
        third.activate(&Context::default()).unwrap();
        assert!(third.config.enabled);
        assert_eq!(third.config.rules.len(), 7);
    }

    #[test]
    fn presets_append_and_style_rules() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        message(
            &mut p,
            &host,
            json!({ "op": "preset", "name": "spring", "seq": 8 }),
        );
        let reply = last_reply(&host);
        assert_eq!(reply["op"], "state");
        assert_eq!(reply["seq"], 8);
        let rules = reply["state"]["rules"].as_array().unwrap();
        assert_eq!(rules.len(), 10);
        let sent = host.console_rules();
        assert_eq!(sent.len(), 10);
        let red = sent
            .iter()
            .find(|r| r.pattern == "APPLICATION FAILED TO START")
            .unwrap();
        assert_eq!(red.background.as_deref(), Some("red"));
        assert!(red.whole_line);
        let green = sent.iter().find(|r| r.pattern.contains("Started")).unwrap();
        assert_eq!(green.foreground.as_deref(), Some("bright-green"));
    }

    #[test]
    fn the_page_protocol_echoes_seq_and_ignores_garbage() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        let before = host.view_messages().len();
        message(&mut p, &host, json!({ "op": "ready", "seq": 11 }));
        let reply = last_reply(&host);
        assert_eq!(
            (reply["op"].as_str(), reply["seq"].as_u64()),
            (Some("state"), Some(11))
        );
        assert_eq!(reply["palette"].as_array().unwrap().len(), 16);
        assert_eq!(reply["presets"].as_array().unwrap().len(), 4);

        p.handle(
            VIEW,
            ViewEvent::Message("not json".into()),
            &host.invocation(),
        )
        .unwrap();
        message(&mut p, &host, json!({ "op": "nope", "seq": 12 }));
        assert_eq!(
            host.view_messages().len(),
            before + 1,
            "garbage sends nothing back"
        );
    }

    #[test]
    fn preview_and_filter_replies_follow_the_protocol() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        message(
            &mut p,
            &host,
            json!({ "op": "preview", "seq": 5, "text": "a ERROR b\nok" }),
        );
        let reply = last_reply(&host);
        assert_eq!(
            (reply["op"].as_str(), reply["seq"].as_u64()),
            (Some("preview"), Some(5))
        );
        assert_eq!(reply["lines"][0]["spans"][0]["fg"], "bright-red");
        // Default rules are whole-line now, so the whole line is styled.
        assert_eq!(reply["lines"][0]["spans"][0]["s"], 0);
        assert_eq!(reply["lines"][0]["spans"][0]["e"], 9);
        assert_eq!(reply["lines"][1]["spans"].as_array().unwrap().len(), 0);

        message(
            &mut p,
            &host,
            json!({
                "op": "filter", "seq": 6, "text": "INFO a\nERROR b\nWARN c", "pattern": "error", "mode": "include", "ignoreCase": true,
            }),
        );
        let reply = last_reply(&host);
        assert_eq!(
            (reply["op"].as_str(), reply["total"].as_u64()),
            (Some("filter-result"), Some(1))
        );
        assert_eq!(reply["lines"][0]["n"], 2);
        assert_eq!(reply["lines"][0]["spans"][0]["s"], 0);

        message(
            &mut p,
            &host,
            json!({ "op": "filter", "seq": 7, "text": "a", "pattern": "(", "mode": "include" }),
        );
        let reply = last_reply(&host);
        assert!(reply["error"].as_str().unwrap().contains("unclosed"));
        assert_eq!(reply["total"], 0);
    }

    #[test]
    fn selection_and_copy_report_errors_instead_of_failing() {
        let host = MockHost::install().with_capabilities(&["storage", "editor.read", "clipboard"]);
        host.set_setting("language", "\"en\"");
        let mut p = plugin(&host);
        message(&mut p, &host, json!({ "op": "selection", "seq": 3 }));
        let reply = last_reply(&host);
        assert_eq!(reply["text"], Value::Null);
        assert!(reply["error"].as_str().unwrap().contains("editor"));

        host.open_editor("/p/a.txt", "plaintext", "one\ntwo", &[(1, 3, 1, 3)]);
        message(&mut p, &host, json!({ "op": "selection", "seq": 4 }));
        assert_eq!(last_reply(&host)["text"], "two");

        message(
            &mut p,
            &host,
            json!({ "op": "copy", "text": "hi", "seq": 5 }),
        );
        assert_eq!(last_reply(&host)["op"], "copied");
    }

    #[test]
    fn reset_restores_the_defaults() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        p.config.rules.truncate(2);
        p.run_command("reset", &host.invocation(), None).unwrap();
        assert_eq!(p.config.rules.len(), 7);
        assert_eq!(host.console_rules().len(), 7);

        // The page's Reset dialog uses the same behaviour and gets a state
        // reply carrying its seq.
        p.config.rules.truncate(1);
        message(&mut p, &host, json!({ "op": "reset", "seq": 21 }));
        let reply = last_reply(&host);
        assert_eq!(
            (reply["op"].as_str(), reply["seq"].as_u64()),
            (Some("state"), Some(21))
        );
        assert_eq!(reply["state"]["rules"].as_array().unwrap().len(), 7);
        assert_eq!(host.console_rules().len(), 7);
    }

    #[test]
    fn rule_index_is_read_from_the_host_message() {
        assert_eq!(
            rule_index("console rule 3: a pattern is 1-512 bytes"),
            Some(3)
        );
        assert_eq!(rule_index("at most 100 console rules"), None);
        assert_eq!(rule_index("console rule x: no"), None);
    }

    #[test]
    fn the_view_is_a_fragment_with_the_start_state() {
        let host = MockHost::install();
        let mut p = plugin(&host);
        let View {
            body: Body::Html(page),
            toolbar,
            ..
        } = p.render(VIEW, None, &host.invocation()).unwrap()
        else {
            panic!("an html body");
        };
        assert!(!page.contains("<!DOCTYPE") && !page.contains("<html"));
        assert!(page.contains("\"op\":\"state\""));
        assert!(
            page.contains("__START__") == false,
            "the placeholder is replaced"
        );
        assert!(!page.contains("__DONATE__"), "the donation QR is inlined");
        assert!(page.contains("data:image/jpeg;base64,/9j/"), "a JPEG data URI is present");
        assert_eq!(toolbar[0].id, "selection");
        assert!(page.contains("openidea.onMessage"));
    }
}

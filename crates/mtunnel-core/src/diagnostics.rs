use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// One line of backend stderr, rendered for people.
///
/// `event` is the slog message key (such as `tunnel_tier_selected`) and is empty for
/// unstructured lines. `text` never contains raw JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub level: Level,
    pub event: String,
    pub text: String,
    pub attributes: Vec<(String, String)>,
}

impl Record {
    pub fn is_structured(&self) -> bool {
        !self.event.is_empty()
    }

    pub fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// The attributes as `key=value` pairs, or `None` when there are none.
    pub fn detail(&self) -> Option<String> {
        if self.attributes.is_empty() {
            return None;
        }
        let pairs: Vec<String> = self
            .attributes
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        Some(pairs.join("  "))
    }
}

/// Parses one stderr line.
///
/// Three shapes arrive: slog JSON (with `--diagnostic`), Go's default text handler
/// (`2026/08/08 12:34:56 INFO tunnel_tier_selected tier=punch`), and anything else, which
/// passes through verbatim. The text shape matters because the tier and fallback records are
/// emitted even with diagnostics off.
pub fn parse(line: &str) -> Record {
    let trimmed = line.trim();
    if trimmed.starts_with('{')
        && let Some(record) = parse_json(trimmed)
    {
        return record;
    }
    if let Some(record) = parse_slog_text(trimmed) {
        return record;
    }
    Record {
        level: guess_level(trimmed),
        event: String::new(),
        text: trimmed.to_owned(),
        attributes: Vec::new(),
    }
}

fn guess_level(line: &str) -> Level {
    let lower = line.to_ascii_lowercase();
    if line.contains("panic:") || lower.contains("fatal") || lower.contains("error") {
        Level::Error
    } else if lower.contains("warn") {
        Level::Warn
    } else {
        Level::Info
    }
}

fn parse_json(line: &str) -> Option<Record> {
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(line) else {
        return None;
    };

    let mut level = Level::Info;
    let mut event = String::new();
    let mut attributes = Vec::new();

    for (key, value) in object {
        match key.as_str() {
            "time" => {}
            "level" => level = parse_level(&scalar(&value)).unwrap_or(Level::Info),
            "msg" => event = value.as_str().unwrap_or_default().to_owned(),
            _ => flatten(key, &value, &mut attributes),
        }
    }

    // A JSON object without a message is not a slog record; treat it as plain text rather than
    // invent an event name.
    if event.is_empty() {
        return None;
    }

    let text = describe(&event, &attributes);
    Some(Record {
        level,
        event,
        text,
        attributes,
    })
}

fn flatten(key: String, value: &Value, into: &mut Vec<(String, String)>) {
    match value {
        Value::Object(object) => {
            for (nested, value) in object {
                flatten(format!("{key}.{nested}"), value, into);
            }
        }
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(scalar).collect();
            into.push((key, items.join(", ")));
        }
        _ => into.push((key, scalar(value))),
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Object(_) => "{…}".to_owned(),
        Value::Array(_) => "[…]".to_owned(),
    }
}

fn parse_slog_text(line: &str) -> Option<Record> {
    let mut tokens = Tokens { line, cursor: 0 };
    tokens.skip_timestamp();

    let level = parse_level(&tokens.next()?)?;

    // Slog messages here are bare identifiers; a token with '=' means an ordinary sentence.
    let event = tokens.next()?;
    if event.contains('=') {
        return None;
    }

    let mut attributes = Vec::new();
    while let Some(pair) = tokens.next() {
        if let Some((key, value)) = pair.split_once('=')
            && !key.is_empty()
        {
            attributes.push((key.to_owned(), unquote(value)));
        }
    }

    let text = describe(&event, &attributes);
    Some(Record {
        level,
        event,
        text,
        attributes,
    })
}

struct Tokens<'a> {
    line: &'a str,
    cursor: usize,
}

impl Tokens<'_> {
    /// Skips a leading `2026/08/08 12:34:56` when both parts are present.
    fn skip_timestamp(&mut self) {
        let start = self.cursor;
        let has_date = self.next().is_some_and(|date| date.contains('/'));
        if !has_date {
            self.cursor = start;
            return;
        }
        let after_date = self.cursor;
        if !self.next().is_some_and(|clock| clock.contains(':')) {
            self.cursor = after_date;
        }
    }

    /// Reads one space-delimited token, keeping quoted runs (and escapes inside them) together.
    fn next(&mut self) -> Option<String> {
        let rest = &self.line[self.cursor..];
        let skipped = rest.len() - rest.trim_start_matches(' ').len();
        self.cursor += skipped;
        if self.cursor >= self.line.len() {
            return None;
        }

        let mut token = String::new();
        let mut quoted = false;
        let mut chars = self.line[self.cursor..].char_indices().peekable();
        let mut consumed = self.line.len() - self.cursor;

        while let Some((index, c)) = chars.next() {
            match c {
                '"' => quoted = !quoted,
                ' ' if !quoted => {
                    consumed = index;
                    break;
                }
                '\\' if quoted => {
                    if let Some((_, escaped)) = chars.next() {
                        token.push(c);
                        token.push(escaped);
                        continue;
                    }
                }
                _ => {}
            }
            token.push(c);
        }

        self.cursor += consumed;
        Some(token)
    }
}

fn unquote(value: &str) -> String {
    let Some(inner) = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
    else {
        return value.to_owned();
    };
    inner
        .replace("\\\"", "\"")
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\\", "\\")
}

/// Slog renders offsets from a named level as `WARN+1`; only the base name matters.
fn parse_level(token: &str) -> Option<Level> {
    let name = match token.find(['+', '-']) {
        Some(end) if end > 0 => &token[..end],
        _ => token,
    };
    match name.to_ascii_uppercase().as_str() {
        "DEBUG" => Some(Level::Debug),
        "INFO" => Some(Level::Info),
        "WARN" => Some(Level::Warn),
        "ERROR" => Some(Level::Error),
        _ => None,
    }
}

/// Renders a record as a sentence. Unknown events fall back to a humanised name plus pairs.
pub fn describe(event: &str, attributes: &[(String, String)]) -> String {
    let get = |key: &str| {
        attributes
            .iter()
            .find(|(name, value)| name == key && !value.is_empty())
            .map(|(_, value)| value.as_str())
    };
    let error = get("error");
    let with_error = |text: String| match error {
        Some(error) => format!("{text}: {error}"),
        None => text,
    };
    let elapsed = |prefix: &str| {
        get("duration_ms")
            .and_then(duration_text_raw)
            .map(|elapsed| format!(" {prefix} {elapsed}"))
            .unwrap_or_default()
    };

    match event {
        "test_configuration" => {
            let role = if get("role") == Some("host") {
                "Hosting"
            } else {
                "Connecting as client"
            };
            let mut parts = vec![format!("{role} over {}", get("network").unwrap_or("tcp"))];
            if let Some(mode) = get("tunnel_mode") {
                parts.push(match mode {
                    "auto" => "automatic tunnel".to_owned(),
                    mode => format!("{} only", tier_name(Some(mode))),
                });
            }
            if let Some(policy) = get("connection_mode") {
                parts.push(format!("libp2p {policy}"));
            }
            parts.join(" · ")
        }

        "tunnel_tier_selected" => format!("Tunnel running over {}", tier_name(get("tier"))),

        "tunnel_tier_fallback" => with_error(format!(
            "Couldn't use {} ({}{}) — using the libp2p relay",
            tier_name(get("tier")),
            humanise(get("outcome")).unwrap_or_else(|| "failed".to_owned()),
            elapsed("after"),
        )),

        "tunnel_nat_punch" => {
            if get("outcome") == Some("connected") {
                let pair = match (get("selected_local_type"), get("selected_remote_type")) {
                    (Some(local), Some(remote)) => format!(" ({local} to {remote})"),
                    _ => String::new(),
                };
                format!("NAT hole punch succeeded{}{pair}", elapsed("in"))
            } else {
                let outcome = humanise(get("outcome")).unwrap_or_else(|| "failed".to_owned());
                with_error(format!("NAT hole punch {outcome}{}", elapsed("after")))
            }
        }

        "tunnel_punch_retry" => with_error(format!(
            "NAT hole punch attempt {} of {} failed, retrying",
            get("attempt").unwrap_or("?"),
            get("attempts").unwrap_or("?")
        )),

        _ => {
            let mut text = humanise(Some(event)).unwrap_or_else(|| event.to_owned());
            for (key, value) in attributes {
                text.push_str(&format!(" {key}={value}"));
            }
            text
        }
    }
}

pub fn tier_name(tier: Option<&str>) -> String {
    match tier {
        Some("punch") => "the direct path".to_owned(),
        Some("libp2p") => "the libp2p relay".to_owned(),
        None | Some("") => "the tunnel".to_owned(),
        Some(other) => other.to_owned(),
    }
}

/// Turns `tunnel_handshake_failed` or `handshake-failed` into prose.
pub(crate) fn humanise(token: Option<&str>) -> Option<String> {
    let token = token.filter(|token| !token.is_empty())?;
    let text = token
        .strip_prefix("tunnel_")
        .unwrap_or(token)
        .replace(['_', '-'], " ");
    let mut chars = text.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

pub fn duration_text(milliseconds: i64) -> String {
    if milliseconds < 1000 {
        return format!("{milliseconds} ms");
    }
    let seconds = milliseconds as f64 / 1000.0;
    if seconds < 60.0 {
        format!("{seconds:.1} s")
    } else {
        format!(
            "{} min {} s",
            milliseconds / 60_000,
            milliseconds % 60_000 / 1000
        )
    }
}

fn duration_text_raw(raw: &str) -> Option<String> {
    raw.parse().ok().map(duration_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_slog_json_with_flattened_attributes() {
        let record = parse(
            r#"{"time":"2026-08-08T12:00:00Z","level":"WARN","msg":"tunnel_tier_fallback","tier":"punch","outcome":"handshake-failed","duration_ms":6000,"extra":{"a":1},"list":[1,"x"]}"#,
        );

        assert_eq!(record.level, Level::Warn);
        assert_eq!(record.event, "tunnel_tier_fallback");
        assert_eq!(
            record.text,
            "Couldn't use the direct path (Handshake failed after 6.0 s) — using the libp2p relay"
        );
        assert_eq!(record.attribute("extra.a"), Some("1"));
        assert_eq!(record.attribute("list"), Some("1, x"));
        assert_eq!(
            record.detail().unwrap(),
            "tier=punch  outcome=handshake-failed  duration_ms=6000  extra.a=1  list=1, x"
        );
    }

    #[test]
    fn parses_go_text_handler_lines() {
        let record = parse(
            r#"2026/08/08 12:34:56 INFO tunnel_tier_selected tier=punch error="connection refused""#,
        );

        assert_eq!(record.level, Level::Info);
        assert_eq!(record.text, "Tunnel running over the direct path");
        assert_eq!(record.attribute("error"), Some("connection refused"));
    }

    #[test]
    fn level_offsets_and_missing_timestamp_parse() {
        let record = parse("WARN+2 tunnel_punch_retry attempt=1 attempts=3");
        assert_eq!(record.level, Level::Warn);
        assert_eq!(
            record.text,
            "NAT hole punch attempt 1 of 3 failed, retrying"
        );
    }

    #[test]
    fn plain_lines_pass_through_with_a_guessed_level() {
        let record = parse("  panic: something broke ");
        assert!(!record.is_structured());
        assert_eq!(record.level, Level::Error);
        assert_eq!(record.text, "panic: something broke");

        assert_eq!(parse("INFO this=is a sentence").event, "");
        assert_eq!(parse(r#"{"no":"msg"}"#).event, "");
        assert_eq!(parse("a warning here").level, Level::Warn);
    }

    #[test]
    fn unknown_events_fall_back_to_humanised_pairs() {
        let record = parse("DEBUG tunnel_new_thing_happened key=value");
        assert_eq!(record.text, "New thing happened key=value");
    }

    #[test]
    fn formats_durations() {
        assert_eq!(duration_text(250), "250 ms");
        assert_eq!(duration_text(1500), "1.5 s");
        assert_eq!(duration_text(125_000), "2 min 5 s");
    }
}

use std::fmt::Write;

use serde_json::Value;

use crate::{
    domain::{StoredTrace, SNAPSHOT_SCHEMA_VERSION},
    tree_text::render_trace_tree_text,
};

const REDACTED: &str = "[REDACTED]";
const SENSITIVE_KEYS: [&str; 10] = [
    "password",
    "passwd",
    "pwd",
    "token",
    "secret",
    "api_key",
    "apikey",
    "authorization",
    "cookie",
    "email",
];

pub fn trace_markdown(trace: &StoredTrace) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {}", trace.trace.name);
    let _ = writeln!(out);
    let _ = writeln!(out, "- Trace ID: `{}`", trace.trace.id);
    let _ = writeln!(out, "- Schema: `{}`", SNAPSHOT_SCHEMA_VERSION);
    if !trace.trace.app.is_empty() {
        let _ = writeln!(out, "- App: `{}`", trace.trace.app);
    }
    let _ = writeln!(out, "- Status: `{}`", trace.trace.status);
    let _ = writeln!(out, "- Duration: `{}` ms", trace.trace.duration_ms);
    if let Some(input) = &trace.trace.payload.input {
        render_json_section(&mut out, "Input", input);
    }
    if let Some(output) = &trace.trace.payload.output {
        render_json_section(&mut out, "Output", output);
    }
    if let Some(attributes) = &trace.trace.payload.attributes {
        render_json_section(&mut out, "Attributes", attributes);
    }
    if let Some(error) = &trace.trace.payload.error {
        render_json_section(&mut out, "Error", error);
    }
    if !trace.spans.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Execution tree");
        let _ = writeln!(out);
        let _ = writeln!(out, "```text");
        out.push_str(&render_trace_tree_text(trace));
        let _ = writeln!(out, "```");
    }
    out
}

fn render_json_section(out: &mut String, title: &str, value: &Value) {
    let redacted = redact_sensitive(value.clone());
    let _ = writeln!(out);
    let _ = writeln!(out, "## {title}");
    let _ = writeln!(out, "```json");
    let _ = writeln!(
        out,
        "{}",
        serde_json::to_string_pretty(&redacted).unwrap_or_default()
    );
    let _ = writeln!(out, "```");
}

fn redact_sensitive(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    if is_sensitive_key(&key) {
                        (key, Value::String(REDACTED.to_string()))
                    } else {
                        (key, redact_sensitive(value))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(redact_sensitive).collect()),
        other => other,
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SENSITIVE_KEYS.iter().any(|needle| key.contains(needle))
}

use std::fmt::Write;

use serde_json::Value;

use crate::{
    domain::{SNAPSHOT_SCHEMA_VERSION, StoredTrace},
    render::render_trace_tree_text,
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

#[cfg(test)]
mod tests {
    use crate::{
        domain::{Payload, Span, StoredTrace, Trace},
        render::render_trace_tree_text,
    };

    use super::trace_markdown;

    #[test]
    fn markdown_export_redacts_sensitive_payload_keys() {
        let trace = StoredTrace {
            trace: Trace {
                id: "trace_sensitive".into(),
                app: "api".into(),
                name: "login".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    input: Some(serde_json::json!({
                        "email": "alice@example.com",
                        "nested": { "password": "secret123", "ok": true },
                        "items": [{"token": "abc123"}, {"value": 1}],
                    })),
                    output: Some(serde_json::json!({"result": "ok"})),
                    attributes: None,
                    error: None,
                },
            },
            spans: vec![],
        };

        let markdown = trace_markdown(&trace);
        assert!(markdown.contains("[REDACTED]"));
        assert!(!markdown.contains("alice@example.com"));
        assert!(!markdown.contains("secret123"));
        assert!(!markdown.contains("abc123"));
        assert!(markdown.contains("\"ok\": true"));
        assert!(markdown.contains("\"result\": \"ok\""));
    }

    #[test]
    fn markdown_export_renders_trace_tree() {
        let trace = StoredTrace {
            trace: Trace {
                id: "trace-tree".into(),
                app: "api".into(),
                name: "checkout".into(),
                duration_ms: 120,
                status: "ok".into(),
                payload: Payload::default(),
            },
            spans: vec![
                Span {
                    id: "span-root-a".into(),
                    trace_id: "trace-tree".into(),
                    parent_span_id: None,
                    name: "validate-cart".into(),
                    duration_ms: 12,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
                Span {
                    id: "span-root-b".into(),
                    trace_id: "trace-tree".into(),
                    parent_span_id: None,
                    name: "charge-card".into(),
                    duration_ms: 54,
                    status: "error".into(),
                    payload: Payload::default(),
                },
                Span {
                    id: "span-child".into(),
                    trace_id: "trace-tree".into(),
                    parent_span_id: Some("span-root-b".into()),
                    name: "gateway-call".into(),
                    duration_ms: 20,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
            ],
        };

        let markdown = trace_markdown(&trace);
        assert!(markdown.contains("## Execution tree"));
        assert!(markdown.contains("```text"));
        assert!(markdown.contains("checkout 120ms ok"));
        assert!(markdown.contains("charge-card 54ms error"));
        assert!(markdown.contains("validate-cart 12ms ok"));
        assert!(markdown.contains("    └── gateway-call 20ms ok"));
    }

    #[test]
    fn ui_and_markdown_share_tree_text() {
        let trace = StoredTrace {
            trace: Trace {
                id: "trace-consistency".into(),
                app: "api".into(),
                name: "checkout".into(),
                duration_ms: 120,
                status: "ok".into(),
                payload: Payload::default(),
            },
            spans: vec![
                Span {
                    id: "span-a".into(),
                    trace_id: "trace-consistency".into(),
                    parent_span_id: None,
                    name: "validate-cart".into(),
                    duration_ms: 12,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
                Span {
                    id: "span-b".into(),
                    trace_id: "trace-consistency".into(),
                    parent_span_id: Some("span-a".into()),
                    name: "gateway-call".into(),
                    duration_ms: 20,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
            ],
        };

        let ui_tree = render_trace_tree_text(&trace);
        let markdown = trace_markdown(&trace);
        let fenced_tree = markdown
            .split("```text\n")
            .nth(1)
            .and_then(|block| block.split("\n```").next())
            .unwrap();

        assert_eq!(ui_tree.trim(), fenced_tree.trim());
    }
}

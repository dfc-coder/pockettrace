use std::fmt::Write;

use serde_json::Value;

use crate::{
    domain::{SNAPSHOT_SCHEMA_VERSION, StoredTrace},
    render::{render_trace_tree_text, single_line},
};

const REDACTED: &str = "[REDACTED]";
// Mirrored by sdk/python/pockettrace_capture.py; keep both lists aligned.
const SENSITIVE_KEYS: [&str; 16] = [
    "password",
    "passwd",
    "pwd",
    "token",
    "secret",
    "apikey",
    "authorization",
    "cookie",
    "email",
    "bearer",
    "credential",
    "privatekey",
    "session",
    "jwt",
    "passphrase",
    "accesskey",
];
// Short names that would match unrelated keys (class_name, author) as substrings.
const SENSITIVE_EXACT_KEYS: [&str; 3] = ["auth", "xauth", "ssn"];

pub fn trace_markdown(trace: &StoredTrace) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {}", heading_text(&trace.trace.name));
    let _ = writeln!(out);
    let _ = writeln!(out, "- Trace ID: {}", inline_code(&trace.trace.id));
    let _ = writeln!(out, "- Schema: `{}`", SNAPSHOT_SCHEMA_VERSION);
    if !trace.trace.app.is_empty() {
        let _ = writeln!(out, "- App: {}", inline_code(&trace.trace.app));
    }
    let _ = writeln!(out, "- Status: {}", inline_code(&trace.trace.status));
    let _ = writeln!(out, "- Duration: `{}` ms", trace.trace.duration_ms);
    if let Some(input) = &trace.trace.payload.input {
        render_json_section(&mut out, "Input", input);
    }
    if let Some(output) = &trace.trace.payload.output {
        render_json_section(&mut out, "Output", output);
    }
    if let Some(attributes) = &trace.trace.payload.attributes {
        render_json_section(&mut out, "Attributes", &omit_source(attributes.clone()));
    }
    if let Some(error) = &trace.trace.payload.error {
        render_json_section(&mut out, "Error", error);
    }
    if !trace.spans.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Execution tree");
        let _ = writeln!(out);
        let tree = render_trace_tree_text(trace);
        let fence = "`".repeat((longest_backtick_run(&tree) + 1).max(3));
        let _ = writeln!(out, "{fence}text");
        out.push_str(&tree);
        let _ = writeln!(out, "{fence}");
    }
    out
}

fn heading_text(value: &str) -> String {
    let line = single_line(value);
    let mut out = String::with_capacity(line.len());
    for character in line.chars() {
        if character.is_ascii_punctuation() && !matches!(character, '-' | '.') {
            out.push('\\');
        }
        out.push(character);
    }
    out
}

fn inline_code(value: &str) -> String {
    let line = single_line(value);
    if line.is_empty() {
        return String::new();
    }
    let delimiter = "`".repeat(longest_backtick_run(&line) + 1);
    // Backslashes are literal inside code spans; delimiters must not touch content backticks.
    if !line.trim_matches(' ').is_empty()
        && (line.starts_with([' ', '`']) || line.ends_with([' ', '`']))
    {
        format!("{delimiter} {line} {delimiter}")
    } else {
        format!("{delimiter}{line}{delimiter}")
    }
}

fn longest_backtick_run(value: &str) -> usize {
    value
        .as_bytes()
        .split(|&byte| byte != b'`')
        .map(<[u8]>::len)
        .max()
        .unwrap_or_default()
}

fn omit_source(mut value: Value) -> Value {
    if let Some(pt) = value.get_mut("pt").and_then(Value::as_object_mut)
        && let Some(src) = pt.get("src")
    {
        let count = src.as_object().map_or(0, serde_json::Map::len);
        pt.insert("src".into(), serde_json::json!({"omitted": count}));
    }
    value
}

fn render_json_section(out: &mut String, title: &str, value: &Value) {
    let redacted = redact_sensitive(value.clone());
    let _ = writeln!(out);
    let _ = writeln!(out, "## {title}");
    let _ = writeln!(out, "```json");
    let json = serde_json::to_string_pretty(&redacted).unwrap_or_default();
    let escaped = crate::render::escape_json_invisible(&json);
    let _ = writeln!(out, "{escaped}");
    let _ = writeln!(out, "```");
}

pub(crate) fn redact_sensitive(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    if is_sensitive_key(&key) || string_value_is_sensitive(&value) {
                        (key, Value::String(REDACTED.to_string()))
                    } else {
                        (key, redact_sensitive(value))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(redact_sensitive).collect()),
        Value::String(value) if value_is_sensitive(&value) => Value::String(REDACTED.to_string()),
        other => other,
    }
}

pub(crate) fn is_sensitive_key(key: &str) -> bool {
    let key: String = key
        .to_ascii_lowercase()
        .chars()
        .filter(|character| !matches!(character, '-' | '_' | ' '))
        .collect();
    SENSITIVE_EXACT_KEYS.contains(&key.as_str())
        || SENSITIVE_KEYS.iter().any(|needle| key.contains(needle))
}

fn string_value_is_sensitive(value: &Value) -> bool {
    value.as_str().is_some_and(value_is_sensitive)
}

fn value_is_sensitive(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("bearer ")
        || lower.contains("authorization:")
        || lower.split("://").skip(1).any(|rest| {
            rest.split(['/', '?', '#'])
                .next()
                .is_some_and(|authority| authority.contains('@'))
        })
}

#[cfg(test)]
mod tests {
    use crate::{
        domain::{Payload, Span, StoredTrace, Trace},
        render::render_trace_tree_text,
    };

    use super::{Value, trace_markdown};

    #[test]
    fn markdown_metadata_is_literal_and_tree_cannot_close_fence() {
        let trace = StoredTrace {
            trace: Trace {
                id: "id`\n## forged".into(),
                app: "app\r\nmetadata".into(),
                name: "![preview](https://example.invalid/x) <em>name</em>\n```json\nforged".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            spans: vec![Span {
                id: "span".into(),
                trace_id: "id`\n## forged".into(),
                parent_span_id: None,
                name: "hostile\n```\n# injected".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
        };
        let markdown = trace_markdown(&trace);
        assert!(markdown.starts_with(
            "# \\!\\[preview\\]\\(https\\:\\/\\/example.invalid\\/x\\) \\<em\\>name\\<\\/em\\>"
        ));
        assert!(markdown.contains("- Trace ID: ``id`\\n## forged``\n"));
        assert!(markdown.contains("- App: `app\\r\\nmetadata`\n"));
        let tree = markdown.split_once("\n````text\n").unwrap().1;
        assert!(tree.contains("hostile\\n```\\n# injected"));
        assert!(tree.ends_with("\n````\n"));
    }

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
    fn markdown_export_omits_function_source() {
        let trace = StoredTrace {
            trace: Trace {
                id: "source".into(),
                app: String::new(),
                name: "source".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    attributes: Some(
                        serde_json::json!({"pt":{"src":{"abc":{"text":"password = 'secret'","exec":[0]}}}}),
                    ),
                    ..Payload::default()
                },
            },
            spans: vec![],
        };
        let markdown = trace_markdown(&trace);
        assert!(!markdown.contains("password ="));
        assert!(!markdown.contains("secret"));
        assert!(markdown.contains("\"omitted\": 1"));
        let without_source = StoredTrace {
            trace: Trace {
                payload: Payload {
                    attributes: Some(serde_json::json!({"pt":{"kind":"function"}})),
                    ..Payload::default()
                },
                ..trace.trace.clone()
            },
            spans: vec![],
        };
        assert!(trace_markdown(&without_source).contains("function"));
        let malformed_source = StoredTrace {
            trace: Trace {
                payload: Payload {
                    attributes: Some(serde_json::json!({"pt":{"src":["HOSTILE SOURCE"]}})),
                    ..Payload::default()
                },
                ..trace.trace.clone()
            },
            spans: vec![],
        };
        let malformed_export = trace_markdown(&malformed_source);
        assert!(!malformed_export.contains("HOSTILE SOURCE"));
        assert!(malformed_export.contains("\"omitted\": 0"));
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
    fn markdown_tree_renders_legacy_deep_data_without_recursion() {
        let trace_id = "deep";
        let trace = StoredTrace {
            trace: Trace {
                id: trace_id.into(),
                app: String::new(),
                name: "deep".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            spans: (0..5000)
                .map(|index| Span {
                    id: format!("span-{index}"),
                    trace_id: trace_id.into(),
                    parent_span_id: (index > 0).then(|| format!("span-{}", index - 1)),
                    name: "span".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                })
                .collect(),
        };
        let rendered = render_trace_tree_text(&trace);
        assert!(rendered.contains("span 1ms ok"));
    }

    #[test]
    fn markdown_redacts_normalized_keys_credentials_and_escapes_controls() {
        let payload = serde_json::json!({
            "api-key": "one", "API_KEY": "two", "private_key": "three", "Session": "four",
            "credentials": "five", "ssn": "six", "Auth": "seven", "client-secret": "eight",
            "author": "kept", "monkey": "kept", "keyboard": "kept", "authority": "kept",
            "note": "Authorization: Bearer abc", "other": "https://u:pw@host/x",
            "url": "https://host/x?a=1", "text": "email me", "control": "\u{009b}\u{007f}\u{202e}"
        });
        let trace = StoredTrace {
            trace: Trace {
                id: "t".into(),
                app: String::new(),
                name: "n".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    input: Some(payload.clone()),
                    ..Payload::default()
                },
            },
            spans: vec![],
        };
        let markdown = trace_markdown(&trace);
        for secret in [
            "one",
            "two",
            "three",
            "four",
            "five",
            "six",
            "seven",
            "eight",
            "Bearer abc",
            "u:pw",
        ] {
            assert!(!markdown.contains(secret), "leaked {secret}");
        }
        for kept in [
            "author",
            "monkey",
            "keyboard",
            "authority",
            "https://host/x?a=1",
            "email me",
        ] {
            assert!(markdown.contains(kept), "missing {kept}");
        }
        assert!(markdown.contains("\\u009b\\u007f\\u202e"));
        let json = markdown
            .split_once("```json\n")
            .unwrap()
            .1
            .split_once("\n```")
            .unwrap()
            .0;
        let decoded: Value = serde_json::from_str(json).unwrap();
        assert_eq!(decoded["control"], payload["control"]);
    }

    #[test]
    fn markdown_redaction_avoids_substring_false_positives_and_escapes_astral_format_chars() {
        let payload = serde_json::json!({
            "class_name": "kept-class", "process_name": "kept-process", "business_name": "kept-biz",
            "passphrase": "hidden-pass", "access_key": "hidden-access", "ssn": "hidden-ssn",
            "url": "https://h?x=a@b", "tag": "a\u{e0041}b"
        });
        let trace = StoredTrace {
            trace: Trace {
                id: "t".into(),
                app: String::new(),
                name: "n".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    input: Some(payload.clone()),
                    ..Payload::default()
                },
            },
            spans: vec![],
        };
        let markdown = trace_markdown(&trace);
        for kept in ["kept-class", "kept-process", "kept-biz", "https://h?x=a@b"] {
            assert!(markdown.contains(kept), "missing {kept}");
        }
        for hidden in ["hidden-pass", "hidden-access", "hidden-ssn"] {
            assert!(!markdown.contains(hidden), "leaked {hidden}");
        }
        assert!(markdown.contains("\\udb40\\udc41"));
        let json = markdown
            .split_once("```json\n")
            .unwrap()
            .1
            .split_once("\n```")
            .unwrap()
            .0;
        let decoded: Value = serde_json::from_str(json).unwrap();
        assert_eq!(decoded["tag"], payload["tag"]);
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

use serde::Serialize;
use serde_json::{Map, Value};

use crate::export::{is_sensitive_key, redact_sensitive};

const MAX_CHANGES: usize = 20;
const MAX_VALUE_BYTES: usize = 512;

#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub path: String,
    pub before: Value,
    pub after: Value,
}

#[derive(Debug, Default)]
pub struct ValueDiff {
    pub changes: Vec<Change>,
    pub more_changes: usize,
    pub not_comparable: usize,
}

pub fn diff_value(before: &Value, after: &Value, ignored: &[String]) -> ValueDiff {
    let mut result = ValueDiff::default();
    compare(before, after, &mut Vec::new(), ignored, &mut result);
    result
}

fn compare(
    before: &Value,
    after: &Value,
    path: &mut Vec<String>,
    ignored: &[String],
    result: &mut ValueDiff,
) {
    if is_redacted(before) || is_redacted(after) {
        result.not_comparable += 1;
        return;
    }
    if before == after {
        result.not_comparable += count_hidden(before, ignored);
        return;
    }
    if is_tag(before) || is_tag(after) {
        if is_lossy(before) && is_lossy(after) && before == after {
            result.not_comparable += 1;
        } else {
            record(before, after, path, result);
        }
        return;
    }
    match (before, after) {
        (Value::Object(left), Value::Object(right)) => {
            compare_objects(left, right, path, ignored, result)
        }
        (Value::Array(left), Value::Array(right)) => {
            for index in 0..left.len().max(right.len()) {
                path.push(format!("[{index}]"));
                match (left.get(index), right.get(index)) {
                    (Some(a), Some(b)) => compare(a, b, path, ignored, result),
                    (Some(a), None) => record_optional(a, &Value::Null, path, result),
                    (None, Some(b)) => record_optional(&Value::Null, b, path, result),
                    _ => {}
                }
                path.pop();
            }
        }
        _ => record(before, after, path, result),
    }
}

fn compare_objects(
    left: &Map<String, Value>,
    right: &Map<String, Value>,
    path: &mut Vec<String>,
    ignored: &[String],
    result: &mut ValueDiff,
) {
    for (key, before) in left {
        if ignored.iter().any(|item| item == key) {
            continue;
        }
        path.push(key.clone());
        if let Some(after) = right.get(key) {
            compare(before, after, path, ignored, result);
        } else {
            record_optional(before, &Value::Null, path, result);
        }
        path.pop();
    }
    for (key, after) in right {
        if left.contains_key(key) || ignored.iter().any(|item| item == key) {
            continue;
        }
        path.push(key.clone());
        record_optional(&Value::Null, after, path, result);
        path.pop();
    }
}

fn record_optional(before: &Value, after: &Value, path: &[String], result: &mut ValueDiff) {
    if is_redacted(before) || is_redacted(after) {
        result.not_comparable += 1;
    } else if before.is_null() && after.is_null() {
        // Missing fields are compared as null, matching the top-level field rule.
    } else {
        record(before, after, path, result);
    }
}

/// Redacted or truncated tags inside an equal value: equal text there proves nothing.
fn count_hidden(value: &Value, ignored: &[String]) -> usize {
    match value {
        Value::Object(map) if map.contains_key("$pt") => usize::from(is_lossy(value)),
        Value::Object(map) => map
            .iter()
            .filter(|(key, _)| !ignored.iter().any(|item| item == *key))
            .map(|(_, value)| count_hidden(value, ignored))
            .sum(),
        Value::Array(items) => items.iter().map(|item| count_hidden(item, ignored)).sum(),
        _ => 0,
    }
}
fn is_tag(value: &Value) -> bool {
    value.as_object().is_some_and(|map| map.contains_key("$pt"))
}
fn is_redacted(value: &Value) -> bool {
    value.get("$pt").and_then(Value::as_str) == Some("redacted")
}
fn is_lossy(value: &Value) -> bool {
    let Some(tag) = value.get("$pt").and_then(Value::as_str) else {
        return false;
    };
    match tag {
        "redacted" | "more" | "depth" => true,
        "str" => value.get("len").and_then(Value::as_u64).is_some_and(|len| {
            len > value
                .get("head")
                .and_then(Value::as_str)
                .map_or(0, |head| head.chars().count()) as u64
        }),
        "map" => value
            .get("more")
            .and_then(Value::as_u64)
            .is_some_and(|n| n > 0),
        "obj" => value.get("text").is_none(),
        _ => false,
    }
}

fn record(before: &Value, after: &Value, path: &[String], result: &mut ValueDiff) {
    if result.changes.len() >= MAX_CHANGES {
        result.more_changes += 1;
        return;
    }
    let sensitive = path.iter().any(|part| is_sensitive_key(part));
    let before = if sensitive {
        Value::String("[REDACTED]".into())
    } else {
        shorten(redact_sensitive(before.clone()))
    };
    let after = if sensitive {
        Value::String("[REDACTED]".into())
    } else {
        shorten(redact_sensitive(after.clone()))
    };
    let mut shown = String::new();
    for part in path {
        if part.starts_with('[') {
            shown.push_str(part);
        } else {
            if !shown.is_empty() {
                shown.push('.');
            }
            shown.push_str(part);
        }
    }
    result.changes.push(Change {
        path: shown,
        before,
        after,
    });
}

fn shorten(value: Value) -> Value {
    let Ok(json) = serde_json::to_string(&value) else {
        return value;
    };
    if json.len() <= MAX_VALUE_BYTES {
        return value;
    }
    let mut end = MAX_VALUE_BYTES;
    while !json.is_char_boundary(end) {
        end -= 1;
    }
    serde_json::json!({"$pt":"str", "head": &json[..end], "len": json.len()})
}

#[cfg(test)]
mod tests {
    use super::diff_value;
    use serde_json::json;

    #[test]
    fn compares_values_and_ignores_keys() {
        let result = diff_value(
            &json!({"nested":{"kept":1,"ignored":2}}),
            &json!({"nested":{"kept":3,"ignored":4}}),
            &["ignored".to_string()],
        );
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.changes[0].path, "nested.kept");
    }

    #[test]
    fn redacted_values_are_not_comparable() {
        let result = diff_value(&json!({"$pt":"redacted"}), &json!("visible"), &[]);
        assert!(result.changes.is_empty());
        assert_eq!(result.not_comparable, 1);
    }

    #[test]
    fn integer_and_float_differ_while_signed_zero_matches() {
        assert_eq!(diff_value(&json!(10), &json!(10.0), &[]).changes.len(), 1);
        assert!(
            diff_value(&json!(0.0), &json!(-0.0), &[])
                .changes
                .is_empty()
        );
    }

    #[test]
    fn a_missing_key_with_redacted_value_is_not_comparable() {
        let result = diff_value(&json!({"secret": {"$pt":"redacted"}}), &json!({}), &[]);
        assert!(result.changes.is_empty());
        assert_eq!(result.not_comparable, 1);
    }

    #[test]
    fn sensitive_path_records_redacted_values_and_plain_marker_is_ordinary() {
        let result = diff_value(&json!({"api_key":"one"}), &json!({"api_key":"two"}), &[]);
        assert_eq!(result.changes[0].before, json!("[REDACTED]"));
        assert_eq!(result.changes[0].after, json!("[REDACTED]"));
        assert_eq!(
            diff_value(&json!("[REDACTED]"), &json!("visible"), &[])
                .changes
                .len(),
            1
        );
    }

    #[test]
    fn sensitive_values_are_redacted_before_shortening() {
        let before = json!({"password":"hunter2", "data":"a".repeat(600)});
        let after = json!({"password":"different", "data":"b".repeat(600)});
        let result = diff_value(&before, &after, &[]);
        let encoded = serde_json::to_string(&result.changes).unwrap();
        assert!(!encoded.contains("hunter2"));
        assert!(encoded.contains("$pt"));
    }
}

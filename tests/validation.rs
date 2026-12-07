mod support;

use anyhow::Result;
use pockettrace::{
    config,
    domain::{Payload, Snapshot, Span, Trace, validate_snapshot},
};

use support::{INVALID_JSON, MULTI_RUN_JSON, TRACES_JSON};

#[test]
fn snapshot_validation_covers_limits_and_references() {
    let duplicate_trace = r#"{"traces":[{"id":"same","name":"a","duration_ms":1,"status":"ok"},{"id":"same","name":"b","duration_ms":1,"status":"ok"}],"spans":[]}"#;
    let duplicate_span = r#"{"traces":[{"id":"trace","name":"a","duration_ms":1,"status":"ok"}],"spans":[{"id":"same","trace_id":"trace","parent_span_id":null,"name":"a","duration_ms":1,"status":"ok"},{"id":"same","trace_id":"trace","parent_span_id":null,"name":"b","duration_ms":1,"status":"ok"}]}"#;
    let missing_trace = r#"{"traces":[],"spans":[{"id":"span","trace_id":"missing","parent_span_id":null,"name":"a","duration_ms":1,"status":"ok"}]}"#;
    let missing_parent = r#"{"traces":[{"id":"trace","name":"a","duration_ms":1,"status":"ok"}],"spans":[{"id":"span","trace_id":"trace","parent_span_id":"missing","name":"a","duration_ms":1,"status":"ok"}]}"#;
    let empty_parent = r#"{"traces":[{"id":"trace","name":"a","duration_ms":1,"status":"ok"}],"spans":[{"id":"span","trace_id":"trace","parent_span_id":"","name":"a","duration_ms":1,"status":"ok"}]}"#;
    let cycle = r#"{"traces":[{"id":"trace","name":"a","duration_ms":1,"status":"ok"}],"spans":[{"id":"a","trace_id":"trace","parent_span_id":"b","name":"a","duration_ms":1,"status":"ok"},{"id":"b","trace_id":"trace","parent_span_id":"a","name":"b","duration_ms":1,"status":"ok"}]}"#;
    for body in [
        duplicate_trace,
        duplicate_span,
        missing_trace,
        missing_parent,
        empty_parent,
        cycle,
    ] {
        let snapshot: Snapshot = serde_json::from_str(body).unwrap();
        assert!(validate_snapshot(&snapshot).is_err());
    }

    let too_many_traces = Snapshot {
        schema_version: 1,
        traces: (0..=config::MAX_TRACES)
            .map(|id| Trace {
                id: format!("trace_{id}"),
                app: String::new(),
                name: "a".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            })
            .collect(),
        spans: vec![],
    };
    assert!(validate_snapshot(&too_many_traces).is_err());

    let too_many_spans = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace".into(),
            app: String::new(),
            name: "a".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: (0..=config::MAX_SPANS)
            .map(|id| Span {
                id: format!("span_{id}"),
                trace_id: "trace".into(),
                parent_span_id: None,
                name: "a".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            })
            .collect(),
    };
    assert!(validate_snapshot(&too_many_spans).is_err());

    let oversized_payload = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace".into(),
            app: String::new(),
            name: "a".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload {
                input: Some(serde_json::json!(
                    "x".repeat(config::MAX_PAYLOAD_FIELD_BYTES)
                )),
                ..Payload::default()
            },
        }],
        spans: vec![],
    };
    assert!(validate_snapshot(&oversized_payload).is_err());
}

#[test]
fn span_depth_accepts_128_and_rejects_129_independent_of_input_order() {
    let trace = Trace {
        id: "trace".into(),
        app: String::new(),
        name: "run".into(),
        duration_ms: 1,
        status: "ok".into(),
        payload: Payload::default(),
    };
    for depth in [128, 129] {
        let mut spans: Vec<_> = (0..depth)
            .map(|index| Span {
                id: format!("span_{index}"),
                trace_id: "trace".into(),
                parent_span_id: (index > 0).then(|| format!("span_{}", index - 1)),
                name: "span".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            })
            .collect();
        for reverse in [false, true] {
            if reverse {
                spans.reverse();
            }
            let snapshot = Snapshot {
                schema_version: 1,
                traces: vec![trace.clone()],
                spans: spans.clone(),
            };
            assert_eq!(
                validate_snapshot(&snapshot).is_ok(),
                depth == 128,
                "depth={depth}, reverse={reverse}"
            );
            if reverse {
                spans.reverse();
            }
        }
    }
}

#[test]
fn examples_use_supported_schema() -> Result<()> {
    for json in [MULTI_RUN_JSON, TRACES_JSON] {
        let snapshot: Snapshot = serde_json::from_str(json)?;
        assert_eq!(snapshot.schema_version, 1);
        validate_snapshot(&snapshot)?;
    }
    let invalid: Snapshot = serde_json::from_str(INVALID_JSON)?;
    assert_eq!(invalid.schema_version, 1);
    assert!(validate_snapshot(&invalid).is_err());
    Ok(())
}

#[test]
fn validation_errors_escape_control_and_bidi_characters_in_ids() {
    let hostile = "a\u{1b}[31m\u{202e}";
    let duplicate = serde_json::json!({"schema_version":1,"traces":[
        {"id":hostile,"name":"n","duration_ms":1,"status":"ok"},
        {"id":hostile,"name":"n","duration_ms":1,"status":"ok"}],"spans":[]});
    let missing_trace = serde_json::json!({"schema_version":1,"traces":[],"spans":[
        {"id":hostile,"trace_id":hostile,"parent_span_id":null,"name":"n","duration_ms":1,"status":"ok"}]});
    for body in [duplicate, missing_trace] {
        let snapshot: Snapshot = serde_json::from_value(body).unwrap();
        let message = format!("{:#}", validate_snapshot(&snapshot).unwrap_err());
        assert!(message.contains("a\\u{1b}[31m\\u{202e}"), "{message:?}");
        assert!(!message.contains('\u{1b}') && !message.contains('\u{202e}'));
    }
}

#[test]
fn oversized_durations_are_rejected() {
    let trace = r#"{"traces":[{"id":"t","name":"n","duration_ms":9223372036854775808,"status":"ok"}],"spans":[]}"#;
    let span = r#"{"traces":[{"id":"t","name":"n","duration_ms":1,"status":"ok"}],"spans":[{"id":"s","trace_id":"t","parent_span_id":null,"name":"n","duration_ms":9223372036854775808,"status":"ok"}]}"#;
    for body in [trace, span] {
        let snapshot: Snapshot = serde_json::from_str(body).unwrap();
        let error = validate_snapshot(&snapshot).unwrap_err().to_string();
        assert!(error.contains("duration_ms is too large"), "{error}");
    }
}

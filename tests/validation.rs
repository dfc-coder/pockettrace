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
    for body in [
        duplicate_trace,
        duplicate_span,
        missing_trace,
        missing_parent,
        empty_parent,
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

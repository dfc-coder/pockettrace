use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};

use crate::config::{
    MAX_ID_LEN, MAX_NAME_LEN, MAX_PAYLOAD_FIELD_BYTES, MAX_SPANS, MAX_STATUS_LEN, MAX_TRACES,
};

use super::{Payload, Snapshot, Span, SpanId, Trace, TraceId};

pub fn validate_snapshot(snapshot: &Snapshot) -> Result<()> {
    if snapshot.traces.len() > MAX_TRACES {
        bail!("snapshot has too many traces: max {MAX_TRACES}");
    }
    if snapshot.spans.len() > MAX_SPANS {
        bail!("snapshot has too many spans: max {MAX_SPANS}");
    }
    validate_trace_fields(&snapshot.traces)?;
    validate_span_fields(&snapshot.spans)?;
    let trace_ids = validate_trace_ids(&snapshot.traces)?;
    let span_trace_ids = validate_span_ids_and_trace_refs(&snapshot.spans, &trace_ids)?;
    validate_parent_span_refs(&snapshot.spans, &span_trace_ids)
}

fn validate_trace_fields(traces: &[Trace]) -> Result<()> {
    for trace in traces {
        validate_id("trace id", &trace.id.0)?;
        validate_len("trace name", &trace.name, MAX_NAME_LEN)?;
        validate_len("trace status", &trace.status, MAX_STATUS_LEN)?;
        validate_payload(&trace.payload)?;
    }
    Ok(())
}

fn validate_span_fields(spans: &[Span]) -> Result<()> {
    for span in spans {
        validate_id("span id", &span.id.0)?;
        validate_id("span trace_id", &span.trace_id.0)?;
        if let Some(parent_id) = &span.parent_span_id {
            validate_id("span parent_span_id", &parent_id.0)?;
        }
        validate_len("span name", &span.name, MAX_NAME_LEN)?;
        validate_len("span status", &span.status, MAX_STATUS_LEN)?;
        validate_payload(&span.payload)?;
    }
    Ok(())
}

fn validate_id(label: &str, value: &str) -> Result<()> {
    if value.is_empty() {
        bail!("{label} cannot be empty");
    }
    validate_len(label, value, MAX_ID_LEN)
}

fn validate_len(label: &str, value: &str, max: usize) -> Result<()> {
    if value.len() > max {
        bail!("{label} is too long: max {max}");
    }
    Ok(())
}

fn validate_payload(payload: &Payload) -> Result<()> {
    for (label, value) in [
        ("input", &payload.input),
        ("output", &payload.output),
        ("attributes", &payload.attributes),
        ("error", &payload.error),
    ] {
        if let Some(value) = value {
            let len = serde_json::to_vec(value)?.len();
            if len > MAX_PAYLOAD_FIELD_BYTES {
                bail!("payload field {label} is too large: max {MAX_PAYLOAD_FIELD_BYTES}");
            }
        }
    }
    Ok(())
}

fn validate_trace_ids(traces: &[Trace]) -> Result<HashSet<&TraceId>> {
    let mut trace_ids = HashSet::new();
    for trace in traces {
        if !trace_ids.insert(&trace.id) {
            bail!("duplicate trace id: {}", trace.id.0);
        }
    }
    Ok(trace_ids)
}

fn validate_span_ids_and_trace_refs<'a>(
    spans: &'a [Span],
    trace_ids: &HashSet<&TraceId>,
) -> Result<HashMap<&'a SpanId, &'a TraceId>> {
    let mut span_trace_ids = HashMap::new();
    for span in spans {
        if span_trace_ids.contains_key(&span.id) {
            bail!("duplicate span id: {}", span.id.0);
        }
        if !trace_ids.contains(&span.trace_id) {
            bail!(
                "span {} references missing trace_id: {}",
                span.id.0,
                span.trace_id.0
            );
        }
        span_trace_ids.insert(&span.id, &span.trace_id);
    }
    Ok(span_trace_ids)
}

fn validate_parent_span_refs(
    spans: &[Span],
    span_trace_ids: &HashMap<&SpanId, &TraceId>,
) -> Result<()> {
    for span in spans {
        if let Some(parent_id) = &span.parent_span_id {
            let Some(parent_trace_id) = span_trace_ids.get(parent_id) else {
                bail!(
                    "span {} references missing parent_span_id: {}",
                    span.id.0,
                    parent_id.0
                );
            };
            if **parent_trace_id != span.trace_id {
                bail!(
                    "span {} parent {} belongs to trace {} not {}",
                    span.id.0,
                    parent_id.0,
                    parent_trace_id.0,
                    span.trace_id.0
                );
            }
        }
    }
    Ok(())
}

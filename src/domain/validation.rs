use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail};

use crate::config::{
    MAX_ID_LEN, MAX_NAME_LEN, MAX_PAYLOAD_FIELD_BYTES, MAX_SPANS, MAX_STATUS_LEN, MAX_TRACES,
};

use crate::render::single_line;

use super::{Payload, Snapshot, Span, Trace};

pub const SNAPSHOT_SCHEMA_VERSION: u32 = 1;
const MAX_SPAN_DEPTH: usize = 128;

pub fn validate_snapshot(snapshot: &Snapshot) -> Result<()> {
    if snapshot.schema_version != SNAPSHOT_SCHEMA_VERSION {
        bail!(
            "unsupported snapshot schema version: {}",
            snapshot.schema_version
        );
    }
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
    validate_parent_span_refs(&snapshot.spans, &span_trace_ids)?;
    validate_span_hierarchy(&snapshot.spans)
}

fn validate_trace_fields(traces: &[Trace]) -> Result<()> {
    for trace in traces {
        if trace.duration_ms > i64::MAX as u64 {
            bail!("trace duration_ms is too large");
        }
        validate_id("trace id", &trace.id)?;
        validate_len("trace app", &trace.app, MAX_NAME_LEN)?;
        validate_len("trace name", &trace.name, MAX_NAME_LEN)?;
        validate_len("trace status", &trace.status, MAX_STATUS_LEN)?;
        validate_payload(&trace.payload)?;
    }
    Ok(())
}

fn validate_span_fields(spans: &[Span]) -> Result<()> {
    for span in spans {
        if span.duration_ms > i64::MAX as u64 {
            bail!("span duration_ms is too large");
        }
        validate_id("span id", &span.id)?;
        validate_id("span trace_id", &span.trace_id)?;
        if let Some(parent_id) = &span.parent_span_id {
            validate_id("span parent_span_id", parent_id)?;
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

fn validate_trace_ids(traces: &[Trace]) -> Result<HashSet<&str>> {
    let mut trace_ids = HashSet::new();
    for trace in traces {
        if !trace_ids.insert(trace.id.as_str()) {
            bail!("duplicate trace id: {}", single_line(&trace.id));
        }
    }
    Ok(trace_ids)
}

fn validate_span_ids_and_trace_refs<'a>(
    spans: &'a [Span],
    trace_ids: &HashSet<&str>,
) -> Result<HashMap<&'a str, &'a str>> {
    let mut span_trace_ids = HashMap::new();
    for span in spans {
        if span_trace_ids.contains_key(span.id.as_str()) {
            bail!("duplicate span id: {}", single_line(&span.id));
        }
        if !trace_ids.contains(span.trace_id.as_str()) {
            bail!(
                "span {} references missing trace_id: {}",
                single_line(&span.id),
                single_line(&span.trace_id)
            );
        }
        span_trace_ids.insert(span.id.as_str(), span.trace_id.as_str());
    }
    Ok(span_trace_ids)
}

fn validate_span_hierarchy(spans: &[Span]) -> Result<()> {
    let parents: HashMap<&str, Option<&str>> = spans
        .iter()
        .map(|span| (span.id.as_str(), span.parent_span_id.as_deref()))
        .collect();
    let mut depths: HashMap<&str, usize> = HashMap::new();
    let mut path = Vec::new();
    let mut active = HashSet::new();

    for span in spans {
        let mut current = Some(span.id.as_str());
        let mut depth = loop {
            let Some(id) = current else { break 0 };
            if let Some(&depth) = depths.get(id) {
                break depth;
            }
            if !active.insert(id) {
                bail!("span parent references contain a cycle");
            }
            path.push(id);
            current = parents[id];
        };
        for id in path.drain(..).rev() {
            active.remove(id);
            depth += 1;
            if depth > MAX_SPAN_DEPTH {
                bail!("span tree depth exceeds max {MAX_SPAN_DEPTH}");
            }
            depths.insert(id, depth);
        }
    }
    Ok(())
}

fn validate_parent_span_refs(spans: &[Span], span_trace_ids: &HashMap<&str, &str>) -> Result<()> {
    for span in spans {
        if let Some(parent_id) = &span.parent_span_id {
            let Some(parent_trace_id) = span_trace_ids.get(parent_id.as_str()) else {
                bail!(
                    "span {} references missing parent_span_id: {}",
                    single_line(&span.id),
                    single_line(parent_id)
                );
            };
            if *parent_trace_id != span.trace_id {
                bail!(
                    "span {} parent {} belongs to trace {} not {}",
                    single_line(&span.id),
                    single_line(parent_id),
                    single_line(parent_trace_id),
                    single_line(&span.trace_id)
                );
            }
        }
    }
    Ok(())
}

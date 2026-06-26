use serde::Deserialize;

use super::{Payload, SpanId, TraceId};

#[derive(Debug, Deserialize)]
pub struct Snapshot {
    pub traces: Vec<Trace>,
    pub spans: Vec<Span>,
}

pub struct StoredTrace {
    pub trace: Trace,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Trace {
    pub id: TraceId,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
    #[serde(flatten)]
    pub payload: Payload,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Span {
    pub id: SpanId,
    pub trace_id: TraceId,
    pub parent_span_id: Option<SpanId>,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
    #[serde(flatten)]
    pub payload: Payload,
}

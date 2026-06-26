use serde::Deserialize;

#[derive(Debug, Clone, Eq, Hash, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct TraceId(pub String);

#[derive(Debug, Clone, Eq, Hash, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct SpanId(pub String);

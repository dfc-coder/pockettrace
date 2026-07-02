use std::collections::HashMap;

use serde::Deserialize;

use super::Payload;

#[derive(Debug, Deserialize)]
pub struct Snapshot {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub traces: Vec<Trace>,
    pub spans: Vec<Span>,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone)]
pub struct StoredTrace {
    pub trace: Trace,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone)]
pub struct ExecutionTree {
    pub trace: Trace,
    pub roots: Vec<RunNode>,
}

#[derive(Debug, Clone)]
pub struct RunNode {
    pub run: Run,
    pub children: Vec<RunNode>,
}

#[derive(Debug, Clone)]
pub struct Run {
    pub id: String,
    pub trace_id: String,
    pub parent_run_id: Option<String>,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
    pub payload: Payload,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Trace {
    pub id: String,
    #[serde(default)]
    pub app: String,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
    #[serde(flatten)]
    pub payload: Payload,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Span {
    pub id: String,
    pub trace_id: String,
    pub parent_span_id: Option<String>,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
    #[serde(flatten)]
    pub payload: Payload,
}

impl ExecutionTree {
    pub fn from_stored_trace(trace: Trace, runs: Vec<Run>) -> Self {
        let mut by_parent: HashMap<Option<&str>, Vec<&Run>> = HashMap::new();
        for run in &runs {
            by_parent
                .entry(run.parent_run_id.as_deref())
                .or_default()
                .push(run);
        }
        for children in by_parent.values_mut() {
            children.sort_by(|a, b| a.id.cmp(&b.id));
        }
        Self {
            trace,
            roots: build_run_nodes(&by_parent, None),
        }
    }
}

fn build_run_nodes(
    by_parent: &HashMap<Option<&str>, Vec<&Run>>,
    parent: Option<&str>,
) -> Vec<RunNode> {
    by_parent
        .get(&parent)
        .into_iter()
        .flatten()
        .map(|run| RunNode {
            run: (*run).clone(),
            children: build_run_nodes(by_parent, Some(run.id.as_str())),
        })
        .collect()
}

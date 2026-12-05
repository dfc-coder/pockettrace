use anyhow::Result;

use crate::{
    domain::{Payload, Snapshot, StoredTrace, Trace, validate_snapshot},
    storage::{SqliteStore, TraceFilter},
    testing::temp_db,
};

use super::{render_index_page, render_trace_list, render_trace_page};

const MULTI_RUN_JSON: &str = include_str!("../../../examples/multi_run.json");
const TRACES_JSON: &str = include_str!("../../../examples/traces.json");

fn empty_filter() -> TraceFilter {
    TraceFilter {
        app: String::new(),
        q: String::new(),
        status: String::new(),
    }
}

fn trace_for_render(snapshot: &Snapshot, trace_id: &str) -> StoredTrace {
    StoredTrace {
        trace: snapshot
            .traces
            .iter()
            .find(|trace| trace.id == trace_id)
            .unwrap()
            .clone(),
        spans: snapshot
            .spans
            .iter()
            .filter(|span| span.trace_id == trace_id)
            .cloned()
            .collect(),
    }
}

#[test]
fn ui_renders_example_trace_tree() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    validate_snapshot(&snapshot)?;
    let page = render_trace_page(&trace_for_render(&snapshot, "trace_1"))?;
    assert!(page.contains("agent.run 4200ms failed"));
    assert!(page.contains("├── retrieve_docs 120ms ok"));
    assert!(page.contains("├── llm.call 3800ms ok"));
    assert!(page.contains("└── parse_response 14ms failed"));
    Ok(())
}

#[test]
fn storage_and_ui_roundtrip() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let listed = store.list_traces(50, 0, &empty_filter())?;
    assert_eq!(
        listed.iter().map(|t| &t.id).collect::<Vec<_>>(),
        vec!["trace_2", "trace_1"]
    );
    assert_eq!(store.list_traces(1, 1, &empty_filter())?[0].id, "trace_1");
    let page = render_trace_page(&store.load_trace("trace_2")?.unwrap())?;
    assert!(page.contains("batch.run 900ms ok"));
    assert!(page.contains("└── tool.call 220ms ok"));
    Ok(())
}

#[test]
fn ui_pages_render_payload_sections() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(TRACES_JSON)?;
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let trace = render_trace_page(&store.load_trace("trace_bash_rename")?.unwrap())?;
    assert!(!trace.contains("id=\"detail-search\""));
    assert!(trace.contains("<details class=\"evidence-card payload-input\" open>"));
    assert!(!trace.contains("name=\"evidence\""));
    assert!(trace.contains("<h2>Input</h2>"));
    assert!(trace.contains("notes-draft.md"));
    assert!(trace.contains("<h2>Output</h2>"));
    Ok(())
}

#[test]
fn ui_renders_and_escapes_span_payloads() -> Result<()> {
    let snapshot = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_span_payload".into(),
            app: String::new(),
            name: "run".into(),
            duration_ms: 1,
            status: "failed".into(),
            payload: Payload::default(),
        }],
        spans: vec![crate::domain::Span {
            id: "span_error".into(),
            trace_id: "trace_span_payload".into(),
            parent_span_id: None,
            name: "<parse>".into(),
            duration_ms: 1,
            status: "failed".into(),
            payload: Payload {
                error: Some(serde_json::json!({ "message": "trace parsing failed" })),
                ..Payload::default()
            },
        }],
    };
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let page = render_trace_page(&store.load_trace("trace_span_payload")?.unwrap())?;
    assert!(page.contains("/ Span evidence"));
    assert!(page.contains("&lt;parse&gt;"));
    assert!(page.contains("trace parsing failed"));
    assert!(!page.contains("<parse>"));
    Ok(())
}

#[test]
fn ui_escapes_payload_html() -> Result<()> {
    let snapshot = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_script".into(),
            app: String::new(),
            name: "<b>bad</b>".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload {
                input: Some(serde_json::json!({ "html": "<script>alert(1)</script>" })),
                ..Payload::default()
            },
        }],
        spans: vec![],
    };
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let page = render_trace_page(&store.load_trace("trace_script")?.unwrap())?;
    assert!(page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!page.contains("<script>alert(1)</script>"));
    assert!(page.contains("&lt;b&gt;bad&lt;/b&gt;"));
    Ok(())
}

#[test]
fn ui_pages_render_traces() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let index = render_index_page(
        &store.list_traces(50, 0, &empty_filter())?,
        1,
        false,
        &empty_filter(),
    );
    assert!(index.contains("Captured traces"));
    assert!(index.contains("2 traces"));
    assert!(index.contains("trace-row status-failed"));
    assert!(index.contains("Snapshot contract"));
    assert!(index.contains("/traces/trace_1"));
    assert!(index.contains("agent.run"));
    let empty = render_trace_list(&[], 1, false, &empty_filter());
    assert!(empty.contains("No traces captured."));
    assert!(empty.contains("/api/snapshots"));
    let paged = render_trace_list(
        &store.list_traces(1, 0, &empty_filter())?,
        1,
        true,
        &empty_filter(),
    );
    assert!(paged.contains("/?page=2"));
    let filtered = TraceFilter {
        app: String::new(),
        q: "agent".into(),
        status: "failed".into(),
    };
    let filtered_traces = store.list_traces(50, 0, &filtered)?;
    assert_eq!(filtered_traces.len(), 1);
    assert_eq!(filtered_traces[0].id, "trace_1");
    let filtered_html = render_trace_list(&filtered_traces, 1, false, &filtered);
    assert!(filtered_html.contains("value=\"agent\""));
    assert!(!filtered_html.contains("name=\"app\""));
    assert!(!filtered_html.contains("name=\"status\""));
    let encoded_filter = TraceFilter {
        app: "api&worker".into(),
        q: "agent&run=one+two".into(),
        status: "ok".into(),
    };
    let encoded_html = render_trace_list(&filtered_traces, 2, true, &encoded_filter);
    assert!(encoded_html.contains("app=api%26worker"));
    assert!(encoded_html.contains("q=agent%26run%3Done%2Btwo"));
    assert!(encoded_html.contains("status=ok"));
    let status_search = TraceFilter {
        app: String::new(),
        q: "failed".into(),
        status: String::new(),
    };
    assert_eq!(store.list_traces(50, 0, &status_search)?[0].id, "trace_1");
    let trace = render_trace_page(&store.load_trace("trace_2")?.unwrap())?;
    assert!(trace.contains("report-metrics"));
    assert!(trace.contains("status-pill status-ok\">ok</span>"));
    assert!(trace.contains("batch.run 900ms ok"));
    assert!(trace.contains("tool.call 220ms ok"));
    Ok(())
}

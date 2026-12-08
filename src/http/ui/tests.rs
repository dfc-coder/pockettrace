use anyhow::Result;

use crate::{
    domain::{Payload, Snapshot, StoredTrace, Trace, validate_snapshot},
    storage::{SqliteStore, TraceFilter},
    testing::temp_db,
};

use super::{render_graph_page, render_index_page, render_trace_list, render_trace_page};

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
fn all_views_bootstrap_theme_once_before_stylesheet_and_expose_one_toggle() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let stored = trace_for_render(&snapshot, "trace_1");
    let index = render_index_page(&[], 1, false, &empty_filter());
    let detail = render_trace_page(&stored)?;
    let graph = render_graph_page(&stored)?;
    for page in [&index, &detail, &graph] {
        assert_eq!(page.matches("/assets/theme.js").count(), 1);
        assert_eq!(page.matches("class=\"theme-toggle\"").count(), 1);
        assert!(page.find("/assets/theme.js").unwrap() < page.find("/assets/app.css").unwrap());
        assert!(page.contains("aria-label=\"Toggle dark theme\""));
        assert!(page.contains("aria-pressed=\"false\" hidden>"));
    }
    Ok(())
}

#[test]
fn graph_data_block_escapes_hostile_content_and_preserves_graph_data() -> Result<()> {
    let trace = Trace {
        id: "t".into(),
        app: "app".into(),
        name: "run".into(),
        duration_ms: 5,
        status: "ok".into(),
        payload: Payload::default(),
    };
    let make_span = |id: &str, parent: Option<&str>, name: &str, status: &str, payload: Payload| {
        crate::domain::Span {
            id: id.into(),
            trace_id: "t".into(),
            parent_span_id: parent.map(str::to_owned),
            name: name.into(),
            duration_ms: 1,
            status: status.into(),
            payload,
        }
    };
    let stored = StoredTrace {
        trace,
        spans: vec![
            make_span(
                "a",
                None,
                "</script><img src=x onerror=alert(1)>",
                "success",
                Payload::default(),
            ),
            make_span(
                "b",
                Some("a"),
                "bi\u{202e}\u{1b}",
                "error",
                Payload {
                    input: Some(serde_json::json!("\u{2028}\u{2029}<>&")),
                    ..Payload::default()
                },
            ),
            make_span(
                "c",
                Some("missing"),
                "orphan",
                "pending",
                Payload::default(),
            ),
            make_span("d", Some("c"), "child", "weird", Payload::default()),
            make_span("e", Some("f"), "cycle-e", "ok", Payload::default()),
            make_span("f", Some("e"), "cycle-f", "ok", Payload::default()),
        ],
    };
    let page = render_graph_page(&stored)?;
    let block = page
        .split_once("id=\"graph-data\" type=\"application/json\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    assert!(!page.contains("</script><img"));
    assert!(!page.contains("<img src=x"));
    let parsed: serde_json::Value = serde_json::from_str(block)?;
    assert_eq!(
        parsed["spans"][0]["name"],
        "</script><img src=x onerror=alert(1)>"
    );
    assert!(
        block.contains("\\u2028")
            && block.contains("\\u2029")
            && block.contains("\\u003c")
            && block.contains("\\u003e")
            && block.contains("\\u0026")
    );
    assert_eq!(parsed["spans"][1]["name"], "bi\\u{202e}\\u{1b}");
    assert_eq!(parsed["spans"][1]["input"], "\u{2028}\u{2029}<>&");
    assert_eq!(
        parsed["spans"]
            .as_array()
            .unwrap()
            .iter()
            .map(|span| span["state"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["ok", "failed", "running", "unknown", "ok", "ok"]
    );
    assert_eq!(parsed["spans"][0]["parent"], serde_json::Value::Null);
    assert_eq!(parsed["spans"][1]["parent"], 0);
    assert_eq!(parsed["spans"][2]["parent"], serde_json::Value::Null);
    assert_eq!(parsed["spans"][2]["orphan"], true);
    assert_eq!(parsed["spans"][3]["parent"], 2);
    assert_eq!(parsed["spans"][4]["parent"], 5);
    assert_eq!(parsed["spans"][5]["parent"], 4);
    assert_eq!(parsed["spans"][0]["id"], "a");
    assert_eq!(parsed["spans"][0]["duration_ms"], 1);
    assert_eq!(parsed["trace"]["duration_ms"], 5);
    assert!(parsed["spans"][0].get("input").is_some());
    assert!(parsed["spans"][0].get("payload").is_none());
    Ok(())
}

#[test]
fn graph_empty_data_and_five_span_block_are_bounded() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let mut stored = trace_for_render(&snapshot, "trace_1");
    stored.spans.truncate(5);
    let page = render_graph_page(&stored)?;
    let block = page
        .split_once("id=\"graph-data\" type=\"application/json\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    assert!(block.len() < 3 * 1024, "{} bytes", block.len());
    stored.spans.clear();
    let page = render_graph_page(&stored)?;
    let block = page
        .split_once("id=\"graph-data\" type=\"application/json\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let parsed: serde_json::Value = serde_json::from_str(block)?;
    assert_eq!(parsed["spans"], serde_json::json!([]));
    Ok(())
}

#[test]
fn ui_distinguishes_empty_store_from_empty_search() {
    let filter = TraceFilter {
        q: "absent".into(),
        ..empty_filter()
    };
    let results = render_trace_list(&[], 1, false, &filter);
    assert!(results.contains("No matching traces"));
    assert!(!results.contains("No traces captured"));
    assert!(!results.contains("<form"));
    let index = render_index_page(&[], 1, false, &filter);
    let form = index.find("<form").unwrap();
    let result_region = index.find("id=\"trace-results\"").unwrap();
    assert!(form < result_region);
    assert!(index.contains("value=\"absent\""));
}

#[test]
fn ui_places_error_with_its_span() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(TRACES_JSON)?;
    let page = render_trace_page(&trace_for_render(&snapshot, "trace_backend_write"))?;
    let (_, tree) = page.split_once("id=\"execution-path\"").unwrap();
    let row = tree
        .split("<li")
        .find(|row| row.contains("open_file"))
        .unwrap();
    let (row, _) = row.split_once("</li>").unwrap();
    assert!(row.contains("permission denied"));
    assert!(row.contains("<details"));
    assert!(row.contains("os_code"));
    Ok(())
}

#[test]
fn ui_renders_example_trace_tree() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    validate_snapshot(&snapshot)?;
    let page = render_trace_page(&trace_for_render(&snapshot, "trace_1"))?;
    assert!(page.contains("agent.run</h1>"));
    assert!(page.contains("4200 ms"));
    let retrieve = page
        .find("├─</span><strong>retrieve_docs</strong>")
        .unwrap();
    let call = page.find("├─</span><strong>llm.call</strong>").unwrap();
    let parse = page
        .find("└─</span><strong>parse_response</strong>")
        .unwrap();
    assert!(retrieve < call && call < parse);
    assert!(page[parse..].starts_with("└─</span><strong>parse_response</strong><span class=\"duration\">14 ms</span><span class=\"status status-failed\">failed"));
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
    assert!(page.contains("batch.run</h1>"));
    assert!(page.contains("900 ms"));
    assert!(page.contains("└─</span><strong>tool.call</strong>"));
    assert!(page.contains("220 ms"));
    Ok(())
}

#[test]
fn ui_pages_render_payload_sections() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(TRACES_JSON)?;
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let trace = render_trace_page(&store.load_trace("trace_bash_rename")?.unwrap())?;
    assert!(trace.contains("<h2 id=\"trace-payload\">Trace payload</h2>"));
    assert!(trace.contains("<details><summary>Input</summary>"));
    assert!(trace.contains("notes-draft.md"));
    assert!(trace.contains("<details><summary>Output</summary>"));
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
                error: Some(serde_json::json!({ "message": "trace parsing failed <script>" })),
                ..Payload::default()
            },
        }],
    };
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let page = render_trace_page(&store.load_trace("trace_span_payload")?.unwrap())?;
    assert!(page.contains("&lt;parse&gt;"));
    assert!(page.contains("trace parsing failed &lt;script&gt;"));
    assert!(!page.contains("<parse>"));
    assert!(!page.contains("<script>"));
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
fn trace_list_rows_have_sibling_list_and_graph_links_in_filtered_pages() -> Result<()> {
    let summary = crate::storage::TraceSummary {
        id: "odd/<&id".into(),
        name: "hostile <run>".into(),
        app: "app".into(),
        duration_ms: 3,
        status: "failed".into(),
    };
    let filter = TraceFilter {
        app: "app".into(),
        q: "run".into(),
        status: "failed".into(),
    };
    let html = render_trace_list(&[summary], 2, true, &filter);
    assert!(html.contains("href=\"/traces/odd%2F%3C%26id\""));
    assert!(html.contains("href=\"/traces/odd%2F%3C%26id/graph\""));
    assert!(html.contains("aria-label=\"Open graph for hostile &lt;run&gt;\""));
    assert!(html.contains("page=3&amp;app=app&amp;q=run&amp;status=failed"));
    assert!(html.contains(
        "<li class=\"trace-row-item status-failed\"><a class=\"trace-row\" href=\"/traces/odd%2F%3C%26id\">"
    ));
    Ok(())
}

#[test]
fn trace_views_share_one_accessible_header_and_graph_has_no_canvas_heading() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let stored = trace_for_render(&snapshot, "trace_1");
    for (page, active) in [
        (render_trace_page(&stored)?, "List"),
        (render_graph_page(&stored)?, "Graph"),
    ] {
        assert_eq!(page.matches("<h1").count(), 1);
        assert!(page.contains("All traces"));
        assert!(page.contains("trace-meta"));
        assert!(page.contains(&format!(
            "aria-current=\"page\" href=\"/traces/trace_1{}\">{active}</a>",
            if active == "Graph" { "/graph" } else { "" }
        )));
        assert!(page.find("<header class=\"trace-header\"").unwrap() < page.find("<main").unwrap());
        assert!(page.find("<h1").unwrap() < page.find("view-switch").unwrap());
    }
    let graph = render_graph_page(&stored)?;
    assert!(!graph.contains("graph-title"));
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
    assert!(index.contains("<div class=\"trace-columns\" aria-hidden=\"true\"><span>Trace</span><span>Duration</span><span>Status</span><span>Graph</span></div>"));
    assert!(index.contains("trace-row-item status-failed"));
    assert!(!index.contains("role=\"listitem\""));
    assert!(index.contains("/traces/trace_1"));
    assert!(index.contains("agent.run"));
    let empty = render_trace_list(&[], 1, false, &empty_filter());
    assert!(empty.contains("No traces captured"));
    assert!(empty.contains("pockettrace ingest"));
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
    assert!(filtered_html.contains("/traces/trace_1"));
    assert!(!filtered_html.contains("<form"));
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
    assert!(trace.contains("trace-meta"));
    assert!(trace.contains("status status-ok\">ok</span>"));
    assert!(trace.contains("batch.run</h1>"));
    assert!(trace.contains("<strong>tool.call</strong><span class=\"duration\">220 ms</span>"));
    Ok(())
}

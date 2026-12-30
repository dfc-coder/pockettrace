use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::{
    config,
    domain::{Payload, Snapshot, Trace},
    http::worker_pool,
    storage::SqliteStore,
    storage::TraceFilter,
    testing::{
        count_rows, get, http_request, post_snapshot, read_until, snapshot_json, start_test_server,
    },
};

fn list_header(response: String, name: &str) -> String {
    response
        .lines()
        .find(|line| line.starts_with(name))
        .unwrap()
        .to_owned()
}

#[test]
fn trace_graph_http_route_shell_and_assets() -> Result<()> {
    let (addr, _) = start_test_server();
    let snapshot = r#"{"schema_version":1,"traces":[{"id":"x","name":"Graph X","app":"app","duration_ms":1,"status":"ok"},{"id":"graph","name":"Graph ID","duration_ms":1,"status":"ok"},{"id":"a/graph","name":"Slash Graph","duration_ms":1,"status":"ok"}],"spans":[]}"#;
    assert!(post_snapshot(addr, snapshot).starts_with("HTTP/1.1 200 OK"));

    let graph = get(addr, "/traces/x/graph");
    assert!(graph.starts_with("HTTP/1.1 200 OK"));
    assert!(graph.contains("Graph X"));
    assert!(graph.contains("Cache-Control: no-store"));
    let list_csp = list_header(get(addr, "/traces/x"), "Content-Security-Policy:");
    let graph_csp = list_header(graph.clone(), "Content-Security-Policy:");
    assert_eq!(graph_csp, list_csp);
    assert!(!graph_csp.contains("unsafe-inline"));
    assert!(graph.contains("<link rel=\"stylesheet\" href=\"/assets/graph.css\">"));
    assert_eq!(graph.matches("/assets/theme.js").count(), 1);
    let theme_js = get(addr, "/assets/theme.js");
    assert!(theme_js.starts_with("HTTP/1.1 200 OK"));
    assert!(theme_js.contains("Content-Type: application/javascript; charset=utf-8"));
    assert!(theme_js.contains("prefers-color-scheme"));
    assert!(theme_js.contains("localStorage"));
    assert!(graph.contains("<script type=\"module\" src=\"/assets/graph.js\"></script>"));
    assert!(graph.contains("id=\"graph-root\""));
    assert!(graph.contains("<noscript>"));
    assert!(graph.contains("graph needs JavaScript"));
    assert!(graph.contains("View the trace list"));
    assert!(graph.contains("aria-current=\"page\" href=\"/traces/x/graph\">Graph"));
    let list = get(addr, "/traces/x");
    assert!(list.contains("aria-current=\"page\" href=\"/traces/x\">List"));
    assert!(list.contains("href=\"/traces/x/graph\">Graph"));

    for (path, expected, should_graph) in [
        ("/traces/graph", "Graph ID", false),
        ("/traces/graph/graph", "Graph ID", true),
        ("/traces/a%2Fgraph", "Slash Graph", false),
        ("/traces/a%2fgraph", "Slash Graph", false),
        ("/traces/a%2Fgraph/graph", "Slash Graph", true),
        ("/traces/x/graph?page=2", "Graph X", true),
    ] {
        let response = get(addr, path);
        assert!(
            response.starts_with("HTTP/1.1 200 OK"),
            "{path}: {response}"
        );
        assert!(response.contains(expected), "{path}");
        assert_eq!(
            response.contains("id=\"graph-root\""),
            should_graph,
            "{path}"
        );
    }
    let list_404 = get(addr, "/traces/not-found");
    for path in ["/traces/missing/graph", "/traces//graph"] {
        let response = get(addr, path);
        assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{path}");
        assert_eq!(
            response.split("\r\n\r\n").nth(1),
            list_404.split("\r\n\r\n").nth(1)
        );
    }
    let js = get(addr, "/assets/graph.js");
    assert!(js.starts_with("HTTP/1.1 200 OK"));
    assert!(js.contains("Content-Type: application/javascript; charset=utf-8"));
    let css = get(addr, "/assets/graph.css");
    assert!(css.starts_with("HTTP/1.1 200 OK"));
    assert!(css.contains("Content-Type: text/css; charset=utf-8"));
    assert!(get(addr, "/assets/not-graph.js").starts_with("HTTP/1.1 405 Method Not Allowed"));
    assert!(
        http_request(
            addr,
            "GET /traces/x/graph HTTP/1.1\r\nHost: evil.test\r\n\r\n"
        )
        .starts_with("HTTP/1.1 403 Forbidden")
    );
    assert!(
        http_request(
            addr,
            &format!(
                "GET /traces/x/graph HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://evil.test\r\n\r\n"
            )
        )
        .starts_with("HTTP/1.1 403 Forbidden")
    );
    assert!(
        http_request(
            addr,
            &format!(
                "GET /traces/x/graph HTTP/1.1\r\nHost: {addr}\r\nSec-Fetch-Site: cross-site\r\n\r\n"
            )
        )
        .starts_with("HTTP/1.1 403 Forbidden")
    );
    Ok(())
}

#[test]
fn http_body_imports_snapshot() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let body = include_str!("../../examples/multi_run.json");
    assert!(post_snapshot(addr, body).starts_with("HTTP/1.1 200 OK"));
    let store = SqliteStore::open(&db_path)?;
    assert!(store.load_trace("trace_2")?.is_some());
    Ok(())
}

#[test]
fn rejects_name_over_limit_with_reason() {
    let (addr, _) = start_test_server();
    let body = format!(
        r#"{{"schema_version":1,"traces":[{{"id":"t","name":"{}","duration_ms":1,"status":"ok"}}],"spans":[]}}"#,
        "n".repeat(201)
    );
    let response = post_snapshot(addr, &body);
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    assert!(
        response.contains("trace name is too long: max 200"),
        "{response}"
    );
}

#[test]
fn rejects_missing_status_with_field_name() {
    let (addr, _) = start_test_server();
    let response = post_snapshot(
        addr,
        r#"{"schema_version":1,"traces":[{"id":"t","name":"n","duration_ms":1}],"spans":[]}"#,
    );
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    assert!(response.contains("status"), "{response}");
}

#[test]
fn reason_does_not_echo_payload_content() {
    let (addr, _) = start_test_server();
    let body = format!(
        r#"{{"schema_version":1,"traces":[{{"id":"t","name":"{}","duration_ms":1,"status":"ok","input":"SECRET_MARKER_8f3a"}}],"spans":[{{"id":"s","trace_id":"t","name":"s","duration_ms":1,"status":"ok","input":"SECRET_MARKER_8f3a"}}]}}"#,
        "n".repeat(201)
    );
    let response = post_snapshot(addr, &body);
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    assert!(!response.contains("SECRET_MARKER_8f3a"), "{response}");
}

#[test]
fn reason_is_one_line_and_bounded() {
    let (addr, _) = start_test_server();
    let body = format!(
        r#"{{"schema_version":1,"traces":[{{"id":"t","name":"n","duration_ms":"{}","status":"ok"}}],"spans":[]}}"#,
        "d".repeat(5000)
    );
    let response = post_snapshot(addr, &body);
    let body = response.split_once("\r\n\r\n").unwrap().1;
    let reason = body.strip_prefix("bad request: ").unwrap();
    assert!(reason.ends_with('\n'));
    let line = reason.trim_end_matches('\n');
    assert!(
        line.chars().count() <= 200,
        "{} chars",
        line.chars().count()
    );
    assert!(!line.contains('\n') && !line.contains('\r'));
    assert!(!line.chars().any(char::is_control));
}

#[test]
fn conflicting_trace_returns_409_and_stores_nothing() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let first = r#"{"schema_version":1,"traces":[{"id":"trace_conflict","name":"original","duration_ms":1,"status":"ok"}],"spans":[]}"#;
    assert!(post_snapshot(addr, first).starts_with("HTTP/1.1 200 OK"));
    let changed = first.replace("original", "changed");
    let response = post_snapshot(addr, &changed);
    assert!(response.starts_with("HTTP/1.1 409 Conflict"), "{response}");
    assert!(response.contains("trace_conflict"));
    assert_eq!(
        SqliteStore::open(&db_path)?
            .load_trace("trace_conflict")?
            .unwrap()
            .trace
            .name,
        "original"
    );
    Ok(())
}

#[test]
fn conflicting_span_returns_409() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let first = r#"{"schema_version":1,"traces":[{"id":"t","name":"n","duration_ms":1,"status":"ok"}],"spans":[{"id":"s","trace_id":"t","name":"original","duration_ms":1,"status":"ok"}]}"#;
    assert!(post_snapshot(addr, first).starts_with("HTTP/1.1 200 OK"));
    let changed = first.replace("original", "changed");
    let response = post_snapshot(addr, &changed);
    assert!(response.starts_with("HTTP/1.1 409 Conflict"), "{response}");
    assert!(response.contains("span id: s"), "{response}");
    let db = rusqlite::Connection::open(db_path)?;
    let name = db.query_row("SELECT name FROM spans WHERE id = 's'", [], |row| {
        row.get::<_, String>(0)
    })?;
    assert_eq!(name, "original");
    Ok(())
}

#[test]
fn conflict_is_atomic_across_the_snapshot() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let existing = r#"{"schema_version":1,"traces":[{"id":"old","name":"original","duration_ms":1,"status":"ok"}],"spans":[]}"#;
    assert!(post_snapshot(addr, existing).starts_with("HTTP/1.1 200 OK"));
    let attempt = r#"{"schema_version":1,"traces":[{"id":"new","name":"new","duration_ms":1,"status":"ok"},{"id":"old","name":"changed","duration_ms":1,"status":"ok"}],"spans":[]}"#;
    assert!(post_snapshot(addr, attempt).starts_with("HTTP/1.1 409 Conflict"));
    assert!(SqliteStore::open(&db_path)?.load_trace("new")?.is_none());
    Ok(())
}

#[test]
fn identical_replay_returns_200_without_new_rows() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let snapshot = snapshot_json(88);
    assert!(post_snapshot(addr, &snapshot).starts_with("HTTP/1.1 200 OK"));
    let traces = count_rows(&db_path, "traces")?;
    let spans = count_rows(&db_path, "spans")?;
    assert!(post_snapshot(addr, &snapshot).starts_with("HTTP/1.1 200 OK"));
    assert_eq!(count_rows(&db_path, "traces")?, traces);
    assert_eq!(count_rows(&db_path, "spans")?, spans);
    Ok(())
}

#[test]
fn non_conflict_storage_failure_returns_generic_500() {
    let db_path = crate::testing::temp_db();
    let directory = db_path.parent().unwrap().to_path_buf();
    let (addr, _, handle) = start_joinable_server(&directory);
    let response = post_snapshot(addr, &snapshot_json(90));
    assert!(response.starts_with("HTTP/1.1 500 Internal Server Error"));
    assert_eq!(
        response.split_once("\r\n\r\n").unwrap().1,
        "internal server error\n"
    );
    assert!(!response.contains(directory.to_str().unwrap()));
    let _ = http_request(
        addr,
        &format!("POST /api/shutdown HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\n\r\n"),
    );
    handle.join().unwrap();
}

#[test]
fn delete_http_methods_are_not_routes() -> Result<()> {
    let (addr, db_path) = start_test_server();
    assert!(post_snapshot(addr, &snapshot_json(231)).starts_with("HTTP/1.1 200 OK"));
    let delete = http_request(
        addr,
        "DELETE /traces/trace_231 HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Length: 0\r\n\r\n",
    );
    assert!(
        delete.starts_with("HTTP/1.1 405 Method Not Allowed"),
        "{delete}"
    );
    for path in ["/api/delete", "/traces/trace_231"] {
        let response = http_request(
            addr,
            &format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Length: 0\r\n\r\n"),
        );
        assert!(
            response.starts_with("HTTP/1.1 405 Method Not Allowed"),
            "{response}"
        );
    }
    assert!(
        SqliteStore::open(&db_path)?
            .load_trace("trace_231")?
            .is_some()
    );
    Ok(())
}

#[test]
fn trace_filters_decode_query_values() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_filter".into(),
            app: "api&worker".into(),
            name: "agent&run=one+two".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![],
    })?;
    let response = get(
        addr,
        "/?app=api%26worker&q=agent%26run%3Done%2Btwo&status=ok",
    );
    assert!(response.contains("api&amp;worker"));
    assert!(response.contains("agent&amp;run=one+two"));
    assert!(!response.contains("No traces captured."));
    Ok(())
}

#[test]
fn http_search_matches_percent_literally() -> Result<()> {
    let (addr, _) = start_test_server();
    let body = r#"{"schema_version":1,"traces":[{"id":"unrelated","name":"unrelated","duration_ms":1,"status":"ok","output":"payload 100 lorem"},{"id":"literal","name":"literal","duration_ms":1,"status":"ok","output":"payload 100%"}],"spans":[]}"#;
    assert!(post_snapshot(addr, body).starts_with("HTTP/1.1 200 OK"));
    let response = get(addr, "/?q=100%25");
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    assert!(response.contains("/traces/literal"), "{response}");
    assert!(!response.contains("/traces/unrelated"), "{response}");
    Ok(())
}

#[test]
fn custom_loopback_port_accepts_matching_host_and_origin() {
    let (addr, _) = start_test_server();
    let request = format!(
        "GET /health HTTP/1.1\r\nHost: localhost:{}\r\nOrigin: http://localhost:{}\r\n\r\n",
        addr.port(),
        addr.port()
    );
    assert!(http_request(addr, &request).starts_with("HTTP/1.1 200 OK"));
}

#[test]
fn server_finds_unicode_query_values_and_handles_encoded_trace_ids() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "run #43".into(),
            app: "local".into(),
            name: "revisión".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![],
    })?;
    let search = get(addr, "/?q=revisi%C3%B3n");
    assert!(search.contains("href=\"/traces/run%20%2343\""));
    assert!(get(addr, "/traces/run%20%2343").starts_with("HTTP/1.1 200 OK"));
    Ok(())
}

#[test]
fn server_handles_concurrent_posts_and_gets() -> Result<()> {
    let (addr, db_path) = start_test_server();
    assert!(post_snapshot(addr, &snapshot_json(1000)).starts_with("HTTP/1.1 200 OK"));
    let handles = (0..20)
        .map(|id| {
            std::thread::spawn(move || {
                assert!(post_snapshot(addr, &snapshot_json(id)).starts_with("HTTP/1.1 200 OK"))
            })
        })
        .collect::<Vec<_>>();
    assert!(get(addr, "/").starts_with("HTTP/1.1 200 OK"));
    for handle in handles {
        handle.join().unwrap();
    }
    assert!(get(addr, "/traces/trace_1").starts_with("HTTP/1.1 200 OK"));
    assert_eq!(count_rows(&db_path, "traces")?, 21);
    assert_eq!(count_rows(&db_path, "spans")?, 42);
    let db = rusqlite::Connection::open(&db_path)?;
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM spans child JOIN spans parent ON child.parent_span_id = parent.id WHERE child.trace_id != parent.trace_id",
            [],
            |row| row.get::<_, u64>(0),
        )?,
        0
    );
    Ok(())
}

#[test]
fn server_keeps_valid_posts_when_invalid_posts_arrive() -> Result<()> {
    let (addr, db_path) = start_test_server();
    let handles = (0..10)
        .map(|id| {
            std::thread::spawn(move || {
                if id % 2 == 0 {
                    let response = post_snapshot(addr, &snapshot_json(id));
                    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
                } else {
                    assert!(
                        post_snapshot(addr, "{bad json").starts_with("HTTP/1.1 400 Bad Request")
                    );
                }
            })
        })
        .collect::<Vec<_>>();
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(count_rows(&db_path, "traces")?, 5);
    Ok(())
}

#[test]
fn otlp_socket_rejects_ambiguous_framing_and_accepts_chunked() {
    let db_path = crate::testing::temp_db();
    let (addr, shutdown, handle) = start_otlp_joinable_server(&db_path);
    let cases = [
        (
            "duplicate content length",
            "Content-Length: 0\r\nContent-Length: 0\r\n",
        ),
        (
            "content length with transfer encoding",
            "Content-Length: 0\r\nTransfer-Encoding: chunked\r\n",
        ),
        (
            "duplicate transfer encoding",
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n",
        ),
        (
            "unsupported transfer encoding",
            "Transfer-Encoding: gzip\r\n",
        ),
    ];
    for (label, framing) in cases {
        let request = format!(
            "POST /v1/traces HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/x-protobuf\r\n{framing}\r\n"
        );
        let response = http_request(addr, &request);
        assert!(
            response.starts_with("HTTP/1.1 400 Bad Request"),
            "{label}: {response}"
        );
        assert!(
            response.contains("Content-Type: application/x-protobuf"),
            "{label}"
        );
    }

    let chunked = http_request(
        addr,
        &format!(
            "POST /v1/traces HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/x-protobuf\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
        ),
    );
    assert!(chunked.starts_with("HTTP/1.1 200 OK"), "{chunked}");
    assert!(chunked.contains("Content-Type: application/x-protobuf"));

    let shutdown_response = http_request(
        addr,
        &format!("POST /api/shutdown HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\n\r\n"),
    );
    assert!(shutdown_response.starts_with("HTTP/1.1 200 OK"));
    shutdown.store(true, Ordering::Relaxed);
    handle.join().unwrap();
    let _ = std::fs::remove_file(db_path);
}

// Tolerates the server closing early: it may reject on headers and reset unread body bytes.
fn raw_post(addr: std::net::SocketAddr, head_and_body: &[u8]) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.write_all(head_and_body).ok();
    stream.shutdown(Shutdown::Write).ok();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).ok();
    String::from_utf8_lossy(&response).into_owned()
}

fn otlp_post(addr: std::net::SocketAddr, headers: &str, body: &[u8]) -> String {
    let head = format!(
        "POST /v1/traces HTTP/1.1\r\nHost: {addr}\r\n{headers}Content-Length: {}\r\n\r\n",
        body.len()
    );
    raw_post(addr, &[head.as_bytes(), body].concat())
}

// Hand-encoded ExportTraceServiceRequest with one span: only the wire format is under test.
fn otlp_request_bytes() -> Vec<u8> {
    fn field(tag: u8, wire: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![tag << 3 | wire];
        if wire == 2 {
            assert!(payload.len() < 128);
            out.push(payload.len() as u8);
        }
        out.extend_from_slice(payload);
        out
    }
    let span = [
        field(1, 2, &[1; 16]),
        field(2, 2, &[2; 8]),
        field(5, 2, b"root"),
        field(7, 1, &1_000_000u64.to_le_bytes()),
        field(8, 1, &2_000_000u64.to_le_bytes()),
    ]
    .concat();
    let scope = field(2, 2, &span);
    field(1, 2, &field(2, 2, &scope))
}

#[test]
fn otlp_socket_enforces_admission_and_stores_batches_once() -> Result<()> {
    // Opt-in is off by default.
    let (addr, _) = start_test_server();
    let disabled = otlp_post(addr, "Content-Type: application/x-protobuf\r\n", b"");
    assert!(disabled.starts_with("HTTP/1.1 404 Not Found"), "{disabled}");

    let db_path = crate::testing::temp_db();
    SqliteStore::open_or_create(&db_path)?;
    let (addr, shutdown, handle) = start_otlp_joinable_server(&db_path);
    let proto = "Content-Type: application/x-protobuf\r\n";
    let body = otlp_request_bytes();
    let rejected = [
        (
            "wrong content type",
            "Content-Type: application/json\r\n".to_owned(),
            Vec::new(),
            "415",
        ),
        (
            "unsupported encoding",
            format!("{proto}Content-Encoding: br\r\n"),
            Vec::new(),
            "415",
        ),
        (
            "foreign origin",
            format!("{proto}Origin: http://evil.test\r\n"),
            Vec::new(),
            "403",
        ),
        ("malformed protobuf", proto.to_owned(), vec![0xff; 8], "400"),
        (
            "invalid gzip",
            format!("{proto}Content-Encoding: gzip\r\n"),
            body.clone(),
            "400",
        ),
    ];
    for (label, headers, payload, status) in rejected {
        let response = otlp_post(addr, &headers, &payload);
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status} ")),
            "{label}: {response}"
        );
        assert!(
            response.contains("Content-Type: application/x-protobuf"),
            "{label}"
        );
    }
    let oversized = http_request(
        addr,
        &format!(
            "POST /v1/traces HTTP/1.1\r\nHost: {addr}\r\n{proto}Content-Length: {}\r\n\r\n",
            config::MAX_BODY_BYTES + 1
        ),
    );
    assert!(oversized.starts_with("HTTP/1.1 413 "), "{oversized}");
    assert!(oversized.contains("Content-Type: application/x-protobuf"));
    assert_eq!(count_rows(&db_path, "traces")?, 0);

    let accepted = otlp_post(addr, proto, &body);
    assert!(accepted.starts_with("HTTP/1.1 200 OK"), "{accepted}");
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(&body)?;
    let replay = otlp_post(
        addr,
        &format!("{proto}Content-Encoding: gzip\r\n"),
        &gzip.finish()?,
    );
    assert!(replay.starts_with("HTTP/1.1 200 OK"), "{replay}");
    assert_eq!(count_rows(&db_path, "traces")?, 1);
    assert_eq!(count_rows(&db_path, "spans")?, 1);

    // Chunked bodies stay confined to the OTLP route.
    let chunked = raw_post(
        addr,
        format!(
            "POST /api/snapshots HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
        )
        .as_bytes(),
    );
    assert!(chunked.starts_with("HTTP/1.1 400 Bad Request"), "{chunked}");

    http_request(
        addr,
        &format!("POST /api/shutdown HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\n\r\n"),
    );
    shutdown.store(true, Ordering::Relaxed);
    handle.join().unwrap();
    Ok(())
}

#[test]
fn security_controls_return_controlled_responses() {
    let (addr, _) = start_test_server();
    assert!(http_request(addr, "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: 1048577\r\n\r\n").starts_with("HTTP/1.1 413 Payload Too Large"));
    assert!(
        http_request(
            addr,
            &format!(
                "GET / HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nX-Fill: {}\r\n\r\n",
                "a".repeat(config::MAX_HEADER_BYTES)
            )
        )
        .starts_with("HTTP/1.1 400 Bad Request")
    );
    let unsupported = http_request(
        addr,
        "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{}",
    );
    assert!(unsupported.starts_with("HTTP/1.1 415 Unsupported Media Type"));
    assert!(unsupported.contains("unsupported media type"));
    assert!(
        http_request(
            addr,
            "POST /unknown HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Length: 0\r\n\r\n"
        )
        .starts_with("HTTP/1.1 405 Method Not Allowed")
    );
    assert!(
        http_request(addr, "GET / HTTP/1.1\r\nHost: evil.test\r\n\r\n")
            .starts_with("HTTP/1.1 403 Forbidden")
    );
    assert!(http_request(addr, "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nOrigin: http://evil.test\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}").starts_with("HTTP/1.1 403 Forbidden"));
    let malformed = post_snapshot(addr, "{bad json");
    assert!(malformed.starts_with("HTTP/1.1 400 Bad Request"));
    assert!(!malformed.contains(".pockettrace"));
    assert!(!malformed.contains("panicked"));
    assert!(!malformed.contains("backtrace"));
}

#[test]
fn http_snapshot_at_exact_body_limit_is_accepted() {
    let (addr, _) = start_test_server();
    let mut body = br#"{"traces":[],"spans":[]}"#.to_vec();
    body.resize(config::MAX_BODY_BYTES, b' ');
    assert!(
        post_snapshot(addr, std::str::from_utf8(&body).unwrap()).starts_with("HTTP/1.1 200 OK")
    );
}

#[test]
fn oversized_http_snapshot_does_not_create_database() {
    let (addr, db_path) = start_test_server();
    std::fs::remove_file(&db_path).unwrap();
    let request = format!(
        "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        config::MAX_BODY_BYTES + 1
    );
    let response = http_request(addr, &request);
    assert!(response.starts_with("HTTP/1.1 413 Payload Too Large"));
    assert!(!db_path.exists());
}

#[test]
fn invalid_http_snapshot_does_not_create_database() {
    let (addr, db_path) = start_test_server();
    std::fs::remove_file(&db_path).unwrap();
    let response = post_snapshot(
        addr,
        r#"{"traces":[{"id":"trace","name":"trace","duration_ms":1,"status":"ok"}],"spans":[{"id":"child","trace_id":"trace","parent_span_id":"missing","name":"child","duration_ms":1,"status":"failed"}]}"#,
    );
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    assert!(!db_path.exists());
}

#[test]
fn http_parser_rejects_ambiguous_or_malformed_requests() {
    let (addr, _) = start_test_server();
    let oversized_path = format!(
        "GET /{} HTTP/1.1\r\nHost: 127.0.0.1:4319\r\n\r\n",
        "x".repeat(config::MAX_PATH_LEN)
    );
    let cases = [
        ("missing version", "GET /\r\nHost: 127.0.0.1:4319\r\n\r\n".to_string()),
        ("unsupported version", "GET / HTTP/1.0\r\nHost: 127.0.0.1:4319\r\n\r\n".to_string()),
        ("extra request parts", "GET / HTTP/1.1 extra\r\nHost: 127.0.0.1:4319\r\n\r\n".to_string()),
        ("invalid method", "get / HTTP/1.1\r\nHost: 127.0.0.1:4319\r\n\r\n".to_string()),
        ("malformed header", "GET / HTTP/1.1\r\nBadHeader\r\n\r\n".to_string()),
        ("empty header name", "GET / HTTP/1.1\r\n: bad\r\n\r\n".to_string()),
        ("missing content length", "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\n\r\n{}".to_string()),
        ("invalid content length", "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: nope\r\n\r\n{}".to_string()),
        ("duplicate content length", "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\n{}".to_string()),
        ("transfer encoding", "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n{}".to_string()),
        ("incomplete body", "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{}".to_string()),
        ("oversized path", oversized_path),
        (
            "oversized request line",
            format!("GET /{} HTTP/1.1\r\n", "x".repeat(config::MAX_HEADER_BYTES)),
        ),
    ];
    for (label, request) in cases {
        assert!(
            http_request(addr, &request).starts_with("HTTP/1.1 400 Bad Request"),
            "{label} should be 400"
        );
    }
}

#[test]
fn closed_connections_before_complete_headers_get_no_response() {
    let (addr, _) = start_test_server();
    for bytes in [
        b"".as_slice(),
        b"GET /".as_slice(),
        b"GET / HTTP/1.1\r\n".as_slice(),
        b"GET / HTTP/1.1\r\nHost: 127.0.0.1".as_slice(),
    ] {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(bytes).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(
            response.is_empty(),
            "closed connection got response: {response:?}"
        );
    }
}

#[test]
fn client_disconnect_during_response_is_ignored() {
    let (addr, _) = start_test_server();
    assert!(post_snapshot(addr, &snapshot_json(1)).starts_with("HTTP/1.1 200 OK"));
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .write_all(b"GET /traces/trace_1 HTTP/1.1\r\nHost: 127.0.0.1:4319\r\n\r\n")
        .unwrap();
    drop(stream);
    assert!(get(addr, "/").starts_with("HTTP/1.1 200 OK"));
}

#[test]
fn invalid_snapshot_http_errors_are_generic() {
    let (addr, _) = start_test_server();
    let response = post_snapshot(
        addr,
        r#"{"traces":[],"spans":[{"id":"span","trace_id":"missing","parent_span_id":null,"name":"a","duration_ms":1,"status":"ok"}]}"#,
    );
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    for forbidden in [
        ".pockettrace",
        "SQL",
        "rusqlite",
        "panicked",
        "backtrace",
        "src/",
        "http::",
        "storage::",
    ] {
        assert!(
            !response.contains(forbidden),
            "leaked {forbidden}: {response}"
        );
    }
}

#[test]
fn html_responses_include_security_headers() {
    let (addr, _) = start_test_server();
    assert!(post_snapshot(addr, &snapshot_json(1)).starts_with("HTTP/1.1 200 OK"));
    let response = get(addr, "/traces/trace_1");
    assert!(response.contains("X-Content-Type-Options: nosniff"));
    assert!(response.contains("Referrer-Policy: no-referrer"));
    assert!(response.contains("Content-Security-Policy: default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'self'; frame-ancestors 'none'"));
    assert!(response.contains("Content-Type: text/html; charset=utf-8"));
}

#[test]
fn index_page_has_local_reactive_asset_and_partial() {
    let (addr, _) = start_test_server();
    assert!(post_snapshot(addr, &snapshot_json(1)).starts_with("HTTP/1.1 200 OK"));
    let index = get(addr, "/");
    assert!(index.contains("<link rel=\"stylesheet\" href=\"/assets/app.css\">"));
    assert!(index.contains("Local trace inspector"));
    assert!(index.contains("<h1>Captured traces</h1>"));
    assert!(!index.contains("id=\"shutdown\""));
    assert!(index.contains("id=\"trace-results\""));
    assert!(index.contains("<script src=\"/assets/app.js\" defer></script>"));
    let css = get(addr, "/assets/app.css");
    assert!(css.contains("Content-Type: text/css; charset=utf-8"));
    assert!(css.contains(".trace-row-item.status-failed"));
    let app = get(addr, "/assets/app.js");
    assert!(app.contains("new EventSource('/api/events')"));
    assert!(app.contains("visibilitychange"));
    assert!(!app.contains("/api/shutdown"));
    let partial = get(addr, "/partials/traces");
    assert!(partial.contains("/traces/trace_1"));
    assert!(partial.contains("trace-row-item status-ok"));
    assert!(partial.contains("/traces/trace_1/graph"));
    assert!(!partial.contains("<form"));
}

fn start_otlp_joinable_server(
    db_path: &std::path::Path,
) -> (
    std::net::SocketAddr,
    Arc<AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = Arc::new(AtomicBool::new(false));
    let thread_shutdown = Arc::clone(&shutdown);
    let path = db_path.to_path_buf();
    let handle = std::thread::spawn(move || {
        worker_pool::run_server_with_otlp(listener, path, thread_shutdown, true).unwrap();
    });
    (addr, shutdown, handle)
}

fn start_joinable_server(
    db_path: &std::path::Path,
) -> (
    std::net::SocketAddr,
    Arc<AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = Arc::new(AtomicBool::new(false));
    let thread_shutdown = Arc::clone(&shutdown);
    let path = db_path.to_path_buf();
    let handle = std::thread::spawn(move || {
        worker_pool::run_server(listener, path, thread_shutdown).unwrap();
    });
    (addr, shutdown, handle)
}

#[test]
fn health_median_latency_is_low() {
    let (addr, _) = start_test_server();
    let mut latencies = (0..20)
        .map(|_| {
            let started = Instant::now();
            assert!(get(addr, "/health").starts_with("HTTP/1.1 200 OK"));
            started.elapsed()
        })
        .collect::<Vec<_>>();
    latencies.sort_unstable();
    assert!(
        latencies[latencies.len() / 2] < Duration::from_millis(20),
        "median health latency: {:?}",
        latencies[latencies.len() / 2]
    );
}

#[test]
fn shutdown_exits_promptly_and_database_survives_restart() -> Result<()> {
    let db_path = crate::testing::temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "shutdown_trace".into(),
            app: "test".into(),
            name: "before shutdown".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![],
    })?;
    drop(store);

    let (addr, shutdown, handle) = start_joinable_server(&db_path);
    let response = http_request(
        addr,
        &format!("POST /api/shutdown HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\n\r\n"),
    );
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    let started = Instant::now();
    handle.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(shutdown.load(Ordering::Relaxed));

    let (addr, shutdown, handle) = start_joinable_server(&db_path);
    let store = SqliteStore::open(&db_path)?;
    let traces = store.list_traces(
        10,
        0,
        &TraceFilter {
            app: String::new(),
            q: String::new(),
            status: String::new(),
        },
    )?;
    assert!(traces.iter().any(|trace| trace.id == "shutdown_trace"));
    drop(store);
    let response = http_request(
        addr,
        &format!("POST /api/shutdown HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\n\r\n"),
    );
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    handle.join().unwrap();
    assert!(shutdown.load(Ordering::Relaxed));
    std::fs::remove_dir_all(db_path.parent().unwrap())?;
    Ok(())
}

#[test]
fn health_endpoint_reports_local_liveness_without_sensitive_data() {
    let (addr, _) = start_test_server();
    let response = get(addr, "/health");
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    assert!(response.contains("ok\n"));
    assert!(!response.contains(".pockettrace"));
    assert!(!response.contains("trace_"));
}

#[test]
fn shutdown_endpoint_stops_server() {
    let (addr, _) = start_test_server();
    let response = http_request(
        addr,
        "POST /api/shutdown HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Length: 0\r\n\r\n",
    );
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(TcpStream::connect(addr).is_err());
}

#[test]
fn query_snapshot_import_and_huge_page_are_handled() {
    let (addr, _) = start_test_server();
    let body = snapshot_json(987);
    let request = format!(
        "POST /api/snapshots?x=1 HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    assert!(http_request(addr, &request).starts_with("HTTP/1.1 200 OK"));
    assert!(get(addr, "/?page=18446744073709551615").starts_with("HTTP/1.1 200 OK"));
    assert!(get(addr, "/partials/traces?page=999999999999999999").starts_with("HTTP/1.1 200 OK"));
}

#[test]
fn host_required_and_fetch_metadata_rejections_are_controlled() {
    let (addr, _) = start_test_server();
    assert!(http_request(addr, "GET / HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 400 Bad Request"));
    for path in ["/", "/api/events"] {
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nSec-Fetch-Site: same-site\r\n\r\n"
        );
        assert!(http_request(addr, &request).starts_with("HTTP/1.1 403 Forbidden"));
    }
}

#[test]
fn request_headers_are_strict() {
    let (addr, _) = start_test_server();
    let body = snapshot_json(990);
    let post = |extra: &str| {
        http_request(
            addr,
            &format!(
                "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        )
    };
    for extra in [
        "Host: 127.0.0.1:4319\r\n",
        "Origin: http://127.0.0.1:4319\r\nOrigin: http://127.0.0.1:4319\r\n",
        "Sec-Fetch-Site: none\r\nSec-Fetch-Site: same-origin\r\n",
        "Bad Name: x\r\n",
    ] {
        assert!(
            post(extra).starts_with("HTTP/1.1 400 Bad Request"),
            "{extra:?}"
        );
    }
    let plus = http_request(
        addr,
        &format!(
            "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: +{}\r\n\r\n{body}",
            body.len()
        ),
    );
    assert!(plus.starts_with("HTTP/1.1 400 Bad Request"));
    let space = http_request(
        addr,
        "GET /health HTTP/1.1\r\nHost : 127.0.0.1:4319\r\n\r\n",
    );
    assert!(space.starts_with("HTTP/1.1 400 Bad Request"));
    assert!(post("").starts_with("HTTP/1.1 200 OK"));
}

/// Smoke test, not a regression test: RUSTSEC-2026-0650 (serde_json < 1.0.157) lets
/// `$serde_json::private::RawValue` keys nest past the depth limit. This sends the
/// advisory's payload shape (layers of 120 brackets) at a size within the 1 MiB cap.
/// No crash was reproduced on older versions at that size, so it only checks that
/// the body gets a normal answer and the server stays up.
#[test]
fn raw_value_key_nesting_gets_a_normal_answer() {
    let (addr, _) = start_test_server();
    let mut nested = "1".to_string();
    for _ in 0..100 {
        let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
    }
    let body = format!(
        r#"{{"schema_version":1,"traces":[{{"id":"raw","name":"n","duration_ms":1,"status":"ok","input":{nested}}}],"spans":[]}}"#
    );
    let response = post_snapshot(addr, &body);
    assert!(
        response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.1 400"),
        "{response}"
    );
    assert!(get(addr, "/health").starts_with("HTTP/1.1 200 OK"));
}

#[test]
fn text_plain_snapshot_with_a_query_is_still_rejected() {
    let (addr, db_path) = start_test_server();
    let body = snapshot_json(991);
    let response = http_request(
        addr,
        &format!(
            "POST /api/snapshots?x=1 HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    );
    assert!(response.starts_with("HTTP/1.1 415"));
    assert_eq!(count_rows(&db_path, "traces").unwrap(), 0);
}

#[test]
fn cross_site_fetch_metadata_is_rejected_and_same_origin_allowed() {
    let (addr, db_path) = start_test_server();
    let body = snapshot_json(992);
    for site in ["cross-site", "same-site"] {
        let response = http_request(
            addr,
            &format!(
                "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nSec-Fetch-Site: {site}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        assert!(response.starts_with("HTTP/1.1 403 Forbidden"), "{site}");
    }
    assert_eq!(count_rows(&db_path, "traces").unwrap(), 0);
    for site in ["same-origin", "none"] {
        let response = http_request(
            addr,
            &format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nSec-Fetch-Site: {site}\r\n\r\n"),
        );
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{site}");
    }
}

#[test]
fn responses_carry_cache_corp_and_csp_hardening() {
    let (addr, _) = start_test_server();
    for response in [
        get(addr, "/"),
        get(addr, "/nope-405"),
        get(addr, "/traces/missing"),
    ] {
        for header in [
            "Cache-Control: no-store\r\n",
            "Cross-Origin-Resource-Policy: same-origin\r\n",
            "base-uri 'none'; form-action 'self'\r\n",
        ] {
            assert!(
                response.contains(header),
                "missing {header:?} in {response:?}"
            );
        }
    }
}

#[test]
fn oversized_duration_is_rejected_and_parse_reasons_do_not_echo_values() {
    let (addr, db_path) = start_test_server();
    let huge = r#"{"schema_version":1,"traces":[{"id":"t","name":"n","duration_ms":18446744073709551615,"status":"ok"}],"spans":[]}"#;
    let response = post_snapshot(addr, huge);
    assert!(
        response.starts_with("HTTP/1.1 400 Bad Request"),
        "{response}"
    );
    assert!(response.contains("duration_ms is too large"));
    assert_eq!(count_rows(&db_path, "traces").unwrap(), 0);
    for (body, secret) in [
        (
            r#"{"schema_version":1,"traces":[{"id":"t","name":"n","duration_ms":"SECRET-TOKEN-abc123","status":"ok"}],"spans":[]}"#,
            "SECRET-TOKEN-abc123",
        ),
        (
            r#"{"schema_version":1,"traces":[{"id":"t","name":"n","duration_ms":{"password":"hunter2"},"status":"ok"}],"spans":[]}"#,
            "hunter2",
        ),
        (
            r#"{"schema_version":"SECRET-V","traces":[],"spans":[]}"#,
            "SECRET-V",
        ),
    ] {
        let response = post_snapshot(addr, body);
        assert!(
            response.starts_with("HTTP/1.1 400 Bad Request"),
            "{response}"
        );
        assert!(!response.contains(secret), "echoed {secret}");
        assert!(response.contains("expected") && response.contains("line 1 column"));
    }
}

#[test]
fn validation_reasons_escape_control_and_bidi_characters_in_ids() {
    let (addr, _) = start_test_server();
    let body = serde_json::json!({"schema_version":1,"traces":[
        {"id":"a\u{1b}[31m\u{202e}","name":"n","duration_ms":1,"status":"ok"},
        {"id":"a\u{1b}[31m\u{202e}","name":"n","duration_ms":1,"status":"ok"}],"spans":[]})
    .to_string();
    let response = post_snapshot(addr, &body);
    assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
    let reason = response.split("\r\n\r\n").nth(1).unwrap();
    assert!(
        !reason.contains('\u{1b}') && !reason.contains('\u{202e}'),
        "{reason:?}"
    );
}

#[test]
fn sse_response_has_hardening_headers() {
    let _guard = SSE_TEST_LOCK.lock().unwrap();
    let (addr, _) = start_test_server();
    let mut events = TcpStream::connect(addr).unwrap();
    events
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    events
        .write_all(format!("GET /api/events HTTP/1.1\r\nHost: {addr}\r\n\r\n").as_bytes())
        .unwrap();
    let head = read_until(&mut events, "\r\n\r\n");
    for header in [
        "Cache-Control: no-store\r\n",
        "Cross-Origin-Resource-Policy: same-origin\r\n",
        "base-uri 'none'; form-action 'self'\r\n",
    ] {
        assert!(head.contains(header), "missing {header:?} in {head:?}");
    }
    events.shutdown(Shutdown::Both).unwrap();
    super::events::broadcast_trace_update();
    std::thread::sleep(Duration::from_millis(50));
}

static SSE_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn snapshot_import_notifies_sse_clients() {
    let _guard = SSE_TEST_LOCK.lock().unwrap();
    let (addr, _) = start_test_server();
    let mut events = TcpStream::connect(addr).unwrap();
    events
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    events
        .write_all(format!("GET /api/events HTTP/1.1\r\nHost: {addr}\r\n\r\n").as_bytes())
        .unwrap();
    assert!(read_until(&mut events, "text/event-stream").contains("HTTP/1.1 200 OK"));

    assert!(post_snapshot(addr, &snapshot_json(77)).starts_with("HTTP/1.1 200 OK"));
    let event = read_until(&mut events, "data: updated");
    assert!(
        event.contains("event: traces"),
        "missing traces event: {event:?}"
    );
    events.shutdown(Shutdown::Both).unwrap();
    super::events::broadcast_trace_update();
    std::thread::sleep(std::time::Duration::from_millis(50));
}

#[test]
fn sse_limit_preserves_workers_for_requests_and_releases_slots() {
    let _guard = SSE_TEST_LOCK.lock().unwrap();
    super::events::broadcast_trace_update();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let (addr, _) = start_test_server();
    let mut streams = Vec::new();
    for _ in 0..2 {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        stream
            .write_all(format!("GET /api/events HTTP/1.1\r\nHost: {addr}\r\n\r\n").as_bytes())
            .unwrap();
        let response = read_until(&mut stream, "text/event-stream");
        assert!(
            response.contains("HTTP/1.1 200 OK"),
            "unexpected SSE response: {response:?}"
        );
        streams.push(stream);
    }

    let rejected = http_request(
        addr,
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:4319\r\n\r\n",
    );
    assert!(rejected.starts_with("HTTP/1.1 503 Service Unavailable"));
    assert!(get(addr, "/health").starts_with("HTTP/1.1 200 OK"));
    streams[0].shutdown(Shutdown::Write).unwrap();
    streams[0].shutdown(Shutdown::Both).unwrap();
    streams.clear();
    assert!(post_snapshot(addr, &snapshot_json(78)).starts_with("HTTP/1.1 200 OK"));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(7);
    while std::time::Instant::now() < deadline {
        let mut replacement = TcpStream::connect(addr).unwrap();
        replacement
            .set_read_timeout(Some(std::time::Duration::from_millis(250)))
            .unwrap();
        replacement
            .write_all(format!("GET /api/events HTTP/1.1\r\nHost: {addr}\r\n\r\n").as_bytes())
            .unwrap();
        let response = read_until(&mut replacement, "text/event-stream");
        if response.contains("HTTP/1.1 200 OK") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("closed SSE stream did not release its subscription");
}

#[test]
fn slow_request_does_not_block_all_workers() {
    let (addr, _) = start_test_server();
    assert!(post_snapshot(addr, &snapshot_json(1000)).starts_with("HTTP/1.1 200 OK"));
    let mut slow = TcpStream::connect(addr).unwrap();
    slow.write_all(b"POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: 2\r\n").unwrap();
    assert!(get(addr, "/").starts_with("HTTP/1.1 200 OK"));
}

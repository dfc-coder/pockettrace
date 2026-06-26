pub mod cli;
pub mod config;
pub mod domain;
pub mod http;
pub mod render;
pub mod storage;

#[cfg(test)]
mod tests {
    use super::{config, domain::*, http, render, storage::SqliteStore};
    use anyhow::Result;
    use std::io::{Read, Write};
    use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
    use std::path::PathBuf;

    fn temp_db() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pockettrace-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("pockettrace.db")
    }

    fn start_test_server(workers: usize, queue_capacity: usize) -> (SocketAddr, PathBuf) {
        let db_path = temp_db();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let config = http::ServerConfig {
            db_path: db_path.clone(),
            workers,
            queue_capacity,
        };
        std::thread::spawn(move || http::serve_listener(listener, config).unwrap());
        (addr, db_path)
    }

    fn http_request(addr: SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        stream.shutdown(Shutdown::Write).ok();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    fn post_snapshot(addr: SocketAddr, body: &str) -> String {
        http_request(
            addr,
            &format!(
                "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            ),
        )
    }

    fn get(addr: SocketAddr, path: &str) -> String {
        http_request(
            addr,
            &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:4319\r\n\r\n"),
        )
    }

    fn snapshot_json(id: usize) -> String {
        format!(
            r#"{{"traces":[{{"id":"trace_{id}","name":"workflow.{id}","duration_ms":1,"status":"ok"}}],"spans":[{{"id":"span_{id}_root","trace_id":"trace_{id}","parent_span_id":null,"name":"root","duration_ms":1,"status":"ok"}},{{"id":"span_{id}_child","trace_id":"trace_{id}","parent_span_id":"span_{id}_root","name":"child","duration_ms":1,"status":"ok"}}]}}"#
        )
    }

    fn trace_for_render(snapshot: &Snapshot, trace_id: &str) -> StoredTrace {
        StoredTrace {
            trace: snapshot
                .traces
                .iter()
                .find(|trace| trace.id.0 == trace_id)
                .unwrap()
                .clone(),
            spans: snapshot
                .spans
                .iter()
                .filter(|span| span.trace_id.0 == trace_id)
                .cloned()
                .collect(),
        }
    }

    #[test]
    fn renders_example_trace_as_tree() -> Result<()> {
        let snapshot: Snapshot = serde_json::from_str(include_str!("../examples/multi_run.json"))?;
        validate_snapshot(&snapshot)?;
        let out = render::render_trace(&trace_for_render(&snapshot, "trace_1"))?;
        assert!(out.contains("agent.run 4200ms failed"));
        assert!(out.contains("├── retrieve_docs 120ms ok"));
        assert!(out.contains("├── llm.call 3800ms ok"));
        assert!(out.contains("└── parse_response 14ms failed"));
        Ok(())
    }

    #[test]
    fn import_list_show_roundtrip() -> Result<()> {
        let snapshot: Snapshot = serde_json::from_str(include_str!("../examples/multi_run.json"))?;
        let mut store = SqliteStore::open_or_create(&temp_db())?;
        store.import_snapshot(&snapshot)?;
        let listed = store.list_traces()?;
        assert_eq!(
            listed.iter().map(|t| &t.id).collect::<Vec<_>>(),
            vec!["trace_1", "trace_2"]
        );
        let out = render::render_trace(&store.load_trace("trace_2")?.unwrap())?;
        assert!(out.contains("batch.run 900ms ok"));
        assert!(out.contains("└── tool.call 220ms ok"));
        Ok(())
    }

    #[test]
    fn http_body_imports_snapshot() -> Result<()> {
        let db_path = temp_db();
        http::router::import_snapshot_body_at(
            include_bytes!("../examples/multi_run.json"),
            &db_path,
        )?;
        let store = SqliteStore::open(&db_path)?;
        assert!(store.load_trace("trace_2")?.is_some());
        Ok(())
    }

    #[test]
    fn ui_pages_render_payload_sections() -> Result<()> {
        let snapshot: Snapshot = serde_json::from_str(include_str!("../examples/traces.json"))?;
        let mut store = SqliteStore::open_or_create(&temp_db())?;
        store.import_snapshot(&snapshot)?;
        let trace = render::render_trace_page(&store.load_trace("trace_bash_rename")?.unwrap())?;
        assert!(trace.contains("<h2>Input</h2>"));
        assert!(trace.contains("notes-draft.md"));
        assert!(trace.contains("<h2>Output</h2>"));
        Ok(())
    }

    #[test]
    fn ui_escapes_payload_html() -> Result<()> {
        let snapshot = Snapshot {
            traces: vec![Trace {
                id: TraceId("trace_script".into()),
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
        let page = render::render_trace_page(&store.load_trace("trace_script")?.unwrap())?;
        assert!(page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!page.contains("<script>alert(1)</script>"));
        assert!(page.contains("&lt;b&gt;bad&lt;/b&gt;"));
        Ok(())
    }

    #[test]
    fn ui_pages_render_traces() -> Result<()> {
        let snapshot: Snapshot = serde_json::from_str(include_str!("../examples/multi_run.json"))?;
        let mut store = SqliteStore::open_or_create(&temp_db())?;
        store.import_snapshot(&snapshot)?;
        let index = render::render_index_page(&store.list_traces()?);
        assert!(index.contains("/traces/trace_1"));
        assert!(index.contains("agent.run"));
        let trace = render::render_trace_page(&store.load_trace("trace_2")?.unwrap())?;
        assert!(trace.contains("batch.run 900ms ok"));
        assert!(trace.contains("tool.call 220ms ok"));
        Ok(())
    }

    #[test]
    fn server_handles_concurrent_posts_and_gets() -> Result<()> {
        let (addr, db_path) = start_test_server(4, 32);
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
        let store = SqliteStore::open(&db_path)?;
        assert_eq!(store.count_traces()?, 21);
        assert_eq!(store.count_spans()?, 42);
        assert_eq!(store.count_cross_trace_parents()?, 0);
        Ok(())
    }

    #[test]
    fn server_keeps_valid_posts_when_invalid_posts_arrive() -> Result<()> {
        let (addr, db_path) = start_test_server(4, 32);
        let handles = (0..10)
            .map(|id| {
                std::thread::spawn(move || {
                    if id % 2 == 0 {
                        assert!(
                            post_snapshot(addr, &snapshot_json(id)).starts_with("HTTP/1.1 200 OK")
                        );
                    } else {
                        assert!(
                            post_snapshot(addr, "{bad json")
                                .starts_with("HTTP/1.1 400 Bad Request")
                        );
                    }
                })
            })
            .collect::<Vec<_>>();
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(SqliteStore::open(&db_path)?.count_traces()?, 5);
        Ok(())
    }

    #[test]
    fn sqlite_config_and_atomic_failure_hold() -> Result<()> {
        let db_path = temp_db();
        let mut store = SqliteStore::open_or_create(&db_path)?;
        assert_eq!(store.journal_mode()?, "wal");
        assert_eq!(store.busy_timeout()?, 5000);
        let good: Snapshot = serde_json::from_str(&snapshot_json(1))?;
        store.import_snapshot(&good)?;
        let bad = Snapshot {
            traces: vec![Trace {
                id: TraceId("trace_2".into()),
                name: "two".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
            spans: vec![Span {
                id: SpanId("span_1_root".into()),
                trace_id: TraceId("trace_2".into()),
                parent_span_id: None,
                name: "collides".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
        };
        assert!(store.import_snapshot(&bad).is_err());
        assert_eq!(store.count_traces()?, 1);
        Ok(())
    }

    #[test]
    fn security_controls_return_controlled_responses() {
        let (addr, _) = start_test_server(2, 2);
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
    fn http_parser_rejects_ambiguous_or_malformed_requests() {
        let (addr, _) = start_test_server(2, 4);
        for request in [
            "GET /\r\nHost: 127.0.0.1:4319\r\n\r\n",
            "GET / HTTP/1.0\r\nHost: 127.0.0.1:4319\r\n\r\n",
            "GET / HTTP/1.1 extra\r\nHost: 127.0.0.1:4319\r\n\r\n",
            "GET / HTTP/1.1\r\nBadHeader\r\n\r\n",
            "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\n\r\n{}",
            "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: nope\r\n\r\n{}",
            "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\n{}",
            "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n{}",
            "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{}",
        ] {
            assert!(http_request(addr, request).starts_with("HTTP/1.1 400 Bad Request"));
        }
        let oversized_path = format!(
            "GET /{} HTTP/1.1\r\nHost: 127.0.0.1:4319\r\n\r\n",
            "x".repeat(config::MAX_PATH_LEN)
        );
        assert!(http_request(addr, &oversized_path).starts_with("HTTP/1.1 400 Bad Request"));
    }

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
            traces: (0..=config::MAX_TRACES)
                .map(|id| Trace {
                    id: TraceId(format!("trace_{id}")),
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
            traces: vec![Trace {
                id: TraceId("trace".into()),
                name: "a".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
            spans: (0..=config::MAX_SPANS)
                .map(|id| Span {
                    id: SpanId(format!("span_{id}")),
                    trace_id: TraceId("trace".into()),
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
            traces: vec![Trace {
                id: TraceId("trace".into()),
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
    fn invalid_snapshot_http_errors_are_generic() {
        let (addr, _) = start_test_server(2, 4);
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
        let (addr, _) = start_test_server(2, 4);
        assert!(post_snapshot(addr, &snapshot_json(1)).starts_with("HTTP/1.1 200 OK"));
        let response = get(addr, "/traces/trace_1");
        assert!(response.contains("X-Content-Type-Options: nosniff"));
        assert!(response.contains("Referrer-Policy: no-referrer"));
        assert!(response.contains("Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'"));
        assert!(response.contains("Content-Type: text/html; charset=utf-8"));
    }

    #[test]
    fn slow_request_does_not_block_all_workers() {
        let (addr, _) = start_test_server(2, 4);
        assert!(post_snapshot(addr, &snapshot_json(1000)).starts_with("HTTP/1.1 200 OK"));
        let mut slow = TcpStream::connect(addr).unwrap();
        slow.write_all(b"POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: 2\r\n").unwrap();
        assert!(get(addr, "/").starts_with("HTTP/1.1 200 OK"));
    }

    #[test]
    fn import_is_atomic() -> Result<()> {
        let existing = Snapshot {
            traces: vec![Trace {
                id: TraceId("trace_1".into()),
                name: "one".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
            spans: vec![Span {
                id: SpanId("span_1".into()),
                trace_id: TraceId("trace_1".into()),
                parent_span_id: None,
                name: "root".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
        };
        let colliding_import = Snapshot {
            traces: vec![
                Trace {
                    id: TraceId("trace_2".into()),
                    name: "two".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
                Trace {
                    id: TraceId("trace_3".into()),
                    name: "three".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
            ],
            spans: vec![Span {
                id: SpanId("span_1".into()),
                trace_id: TraceId("trace_2".into()),
                parent_span_id: None,
                name: "collides".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
        };
        let mut store = SqliteStore::open_or_create(&temp_db())?;
        store.import_snapshot(&existing)?;
        assert!(store.import_snapshot(&colliding_import).is_err());
        assert_eq!(store.count_traces()?, 1);
        Ok(())
    }

    #[test]
    fn rejects_parent_from_another_trace() {
        let snapshot = Snapshot {
            traces: vec![
                Trace {
                    id: TraceId("trace_1".into()),
                    name: "one".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
                Trace {
                    id: TraceId("trace_2".into()),
                    name: "two".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
            ],
            spans: vec![
                Span {
                    id: SpanId("span_1".into()),
                    trace_id: TraceId("trace_1".into()),
                    parent_span_id: None,
                    name: "root".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
                Span {
                    id: SpanId("span_2".into()),
                    trace_id: TraceId("trace_2".into()),
                    parent_span_id: Some(SpanId("span_1".into())),
                    name: "bad".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
            ],
        };
        assert!(validate_snapshot(&snapshot).is_err());
    }
}

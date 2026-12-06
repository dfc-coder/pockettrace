mod support;

use anyhow::Result;
use pockettrace::{
    domain::{Payload, Snapshot, Span, Trace, validate_snapshot},
    storage::{SqliteStore, TraceFilter},
};
use serde_json::json;

use support::{MULTI_RUN_JSON, count_rows, snapshot_json, temp_db};

#[test]
fn delete_trace_removes_its_spans_and_reports_counts() -> Result<()> {
    let db_path = temp_db();
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&snapshot)?;

    let outcome = store.delete_trace("trace_2")?.unwrap();
    assert_eq!(outcome.traces, 1);
    assert_eq!(outcome.spans, 4);
    assert!(store.load_trace("trace_2")?.is_none());
    assert_eq!(store.load_trace("trace_1")?.unwrap().spans.len(), 3);
    assert_eq!(count_rows(&db_path, "traces")?, 1);
    assert_eq!(count_rows(&db_path, "spans")?, 3);
    assert_eq!(store.list_traces(50, 0, &TraceFilter::default())?.len(), 1);
    Ok(())
}

#[test]
fn delete_unknown_trace_changes_nothing() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&serde_json::from_str(MULTI_RUN_JSON)?)?;
    assert!(store.delete_trace("missing")?.is_none());
    assert_eq!(count_rows(&db_path, "traces")?, 2);
    assert_eq!(count_rows(&db_path, "spans")?, 7);
    Ok(())
}

#[test]
fn delete_all_keeps_store_usable() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&serde_json::from_str(MULTI_RUN_JSON)?)?;
    let outcome = store.delete_all()?;
    assert_eq!((outcome.traces, outcome.spans), (2, 7));
    assert_eq!(count_rows(&db_path, "traces")?, 0);
    assert_eq!(count_rows(&db_path, "spans")?, 0);
    store.import_snapshot(&serde_json::from_str(&snapshot_json(9))?)?;
    assert_eq!(count_rows(&db_path, "traces")?, 1);
    Ok(())
}

#[test]
fn delete_failure_rolls_back_spans_and_trace() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&serde_json::from_str(MULTI_RUN_JSON)?)?;
    let raw = rusqlite::Connection::open(&db_path)?;
    raw.execute_batch(
        "CREATE TRIGGER fail_delete BEFORE DELETE ON traces BEGIN SELECT RAISE(ABORT,'boom'); END;",
    )?;
    assert!(store.delete_trace("trace_2").is_err());
    assert_eq!(count_rows(&db_path, "traces")?, 2);
    assert_eq!(count_rows(&db_path, "spans")?, 7);
    Ok(())
}

#[test]
fn delete_overwrites_database_and_wal_markers() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    let snapshot = Snapshot {
        schema_version: 1,
        traces: vec![
            Trace {
                id: "small_erase".into(),
                app: String::new(),
                name: "ERASE_MARKER_5d1c".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Trace {
                id: "large_erase".into(),
                app: String::new(),
                name: "large".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    output: Some(json!(format!(
                        "ERASE_MARKER_large_{}",
                        "x".repeat(60 * 1024)
                    ))),
                    ..Payload::default()
                },
            },
        ],
        spans: vec![],
    };
    store.import_snapshot(&snapshot)?;
    store.delete_all()?;
    drop(store);
    for path in [&db_path, &db_path.with_file_name("pockettrace.db-wal")] {
        if path.exists() {
            let bytes = std::fs::read(path)?;
            assert!(
                !bytes
                    .windows(b"ERASE_MARKER_5d1c".len())
                    .any(|window| window == b"ERASE_MARKER_5d1c")
            );
            assert!(
                !bytes
                    .windows(b"ERASE_MARKER_large_".len())
                    .any(|window| window == b"ERASE_MARKER_large_")
            );
        }
    }
    Ok(())
}

#[test]
fn delete_trace_erases_marker_while_connection_stays_open() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    let trace = |id: &str, marker: &str, size: usize| Trace {
        id: id.into(),
        app: String::new(),
        name: id.into(),
        duration_ms: 1,
        status: "ok".into(),
        payload: Payload {
            output: Some(json!(format!("{marker}{}", "x".repeat(size)))),
            ..Payload::default()
        },
    };
    store.import_snapshot(&Snapshot {
        schema_version: 1,
        traces: vec![
            trace("gone_small", "ROW_MARKER_small_", 10),
            trace("gone_large", "ROW_MARKER_large_", 60 * 1024),
            trace("kept", "ROW_MARKER_kept_", 10),
        ],
        spans: vec![],
    })?;
    assert!(store.delete_trace("gone_small")?.unwrap().wal_truncated);
    assert!(store.delete_trace("gone_large")?.unwrap().wal_truncated);
    // The store stays open: the WAL must have been truncated by the delete itself.
    let mut files = std::fs::read(&db_path)?;
    let wal = db_path.with_file_name(format!(
        "{}-wal",
        db_path.file_name().unwrap().to_string_lossy()
    ));
    if wal.exists() {
        files.extend(std::fs::read(&wal)?);
    }
    let contains = |needle: &[u8]| files.windows(needle.len()).any(|window| window == needle);
    assert!(!contains(b"ROW_MARKER_small_"));
    assert!(!contains(b"ROW_MARKER_large_"));
    assert!(contains(b"ROW_MARKER_kept_"));
    Ok(())
}

#[test]
fn delete_with_reader_does_not_require_wal_truncation() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&serde_json::from_str(MULTI_RUN_JSON)?)?;
    let reader = rusqlite::Connection::open(&db_path)?;
    reader.execute_batch("BEGIN; SELECT * FROM traces;")?;
    let outcome = store.delete_trace("trace_2")?.unwrap();
    assert!(!outcome.wal_truncated);
    assert!(store.load_trace("trace_2")?.is_none());
    reader.execute_batch("ROLLBACK;")?;
    Ok(())
}

#[test]
fn list_traces_matches_search_punctuation_literally() -> Result<()> {
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    let snapshot = Snapshot {
        schema_version: 1,
        traces: vec![
            Trace {
                id: "percent_unrelated".into(),
                app: String::new(),
                name: "percent unrelated".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    output: Some(json!("payload 100 lorem")),
                    ..Payload::default()
                },
            },
            Trace {
                id: "percent_literal".into(),
                app: String::new(),
                name: "percent literal".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    output: Some(json!("payload 100%")),
                    ..Payload::default()
                },
            },
            Trace {
                id: "underscore_unrelated".into(),
                app: String::new(),
                name: "axb".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Trace {
                id: "underscore_literal".into(),
                app: String::new(),
                name: "a_b".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Trace {
                id: "quote".into(),
                app: String::new(),
                name: "a \"quoted\" value".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Trace {
                id: "backslash".into(),
                app: String::new(),
                name: r"a\b".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
        ],
        spans: vec![],
    };
    store.import_snapshot(&snapshot)?;

    let search = |q: &str| {
        store.list_traces(
            50,
            0,
            &TraceFilter {
                q: q.into(),
                ..TraceFilter::default()
            },
        )
    };
    let ids = search("100%")?
        .into_iter()
        .map(|trace| trace.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, ["percent_literal"]);
    let ids = search("a_b")?
        .into_iter()
        .map(|trace| trace.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, ["underscore_literal"]);
    let quoted = search("\"")?;
    assert!(quoted.iter().any(|trace| trace.id == "quote"));
    let empty_store = SqliteStore::open_or_create(&temp_db())?;
    assert!(
        empty_store
            .list_traces(
                50,
                0,
                &TraceFilter {
                    q: "\"".into(),
                    ..TraceFilter::default()
                },
            )?
            .is_empty()
    );
    let ids = search(r"a\b")?
        .into_iter()
        .map(|trace| trace.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, ["backslash"]);
    Ok(())
}

#[test]
fn list_traces_keeps_scope_filters_order_and_pagination() -> Result<()> {
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    let mut traces = (0..52)
        .map(|index| Trace {
            id: format!("page_{index}"),
            app: "api".into(),
            name: "needle query".into(),
            duration_ms: 1,
            status: if index == 51 { "failed" } else { "ok" }.into(),
            payload: Payload::default(),
        })
        .collect::<Vec<_>>();
    traces.push(Trace {
        id: "span_only".into(),
        app: "api".into(),
        name: "other".into(),
        duration_ms: 1,
        status: "ok".into(),
        payload: Payload::default(),
    });
    traces.push(Trace {
        id: "elsewhere".into(),
        app: "api".into(),
        name: "different trace marker".into(),
        duration_ms: 1,
        status: "ok".into(),
        payload: Payload::default(),
    });
    let spans = vec![
        Span {
            id: "span_marker".into(),
            trace_id: "span_only".into(),
            parent_span_id: None,
            name: "plain".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload {
                output: Some(json!("span payload marker")),
                ..Payload::default()
            },
        },
        Span {
            id: "span_id_only_term".into(),
            trace_id: "page_0".into(),
            parent_span_id: None,
            name: "plain".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        },
    ];
    store.import_snapshot(&Snapshot {
        schema_version: 1,
        traces,
        spans,
    })?;

    let matching = |q: &str, status: &str, limit, offset| {
        store.list_traces(
            limit,
            offset,
            &TraceFilter {
                q: q.into(),
                status: status.into(),
                ..TraceFilter::default()
            },
        )
    };
    let span_results = matching("marker", "", 50, 0)?;
    assert_eq!(span_results.len(), 2);
    assert_eq!(span_results[0].id, "elsewhere");
    assert_eq!(span_results[1].id, "span_only");
    assert!(matching("span_id_only_term", "", 50, 0)?.is_empty());
    assert_eq!(matching("ne", "", 50, 0)?.len(), 50);
    let failed = matching("query", "failed", 50, 0)?;
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].id, "page_51");
    let newest_first = matching("query", "", 2, 0)?;
    assert_eq!(newest_first[0].id, "page_51");
    assert_eq!(newest_first[1].id, "page_50");
    assert_eq!(matching("query", "", 2, 2)?[0].id, "page_49");
    Ok(())
}

#[test]
fn execution_tree_construction_uses_parent_links() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&snapshot)?;
    let tree = store.load_execution_tree("trace_2")?.unwrap();
    assert_eq!(tree.roots.len(), 3);
    let agent_step = tree
        .roots
        .iter()
        .find(|node| node.run.id == "span_5")
        .unwrap();
    assert_eq!(agent_step.children.len(), 1);
    assert_eq!(agent_step.children[0].run.id, "span_6");
    Ok(())
}

#[test]
fn overdeep_import_preserves_existing_database() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    let existing: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    store.import_snapshot(&existing)?;
    let invalid = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "too-deep".into(),
            app: String::new(),
            name: "too deep".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: (0..129)
            .map(|index| Span {
                id: format!("depth-{index}"),
                trace_id: "too-deep".into(),
                parent_span_id: (index > 0).then(|| format!("depth-{}", index - 1)),
                name: "span".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            })
            .collect(),
    };
    assert!(store.import_snapshot(&invalid).is_err());
    assert_eq!(count_rows(&db_path, "traces")?, 2);
    assert_eq!(count_rows(&db_path, "spans")?, 7);
    assert!(store.load_trace("too-deep")?.is_none());
    Ok(())
}

#[test]
fn import_snapshot_is_idempotent() -> Result<()> {
    let snapshot: Snapshot = serde_json::from_str(MULTI_RUN_JSON)?;
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&snapshot)?;
    store.import_snapshot(&snapshot)?;
    assert_eq!(count_rows(&db_path, "traces")?, 2);
    assert_eq!(count_rows(&db_path, "spans")?, 7);
    Ok(())
}

#[test]
fn import_snapshot_accepts_child_before_parent() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    let snapshot = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_reordered".into(),
            app: String::new(),
            name: "reordered spans".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![
            Span {
                id: "child".into(),
                trace_id: "trace_reordered".into(),
                parent_span_id: Some("parent".into()),
                name: "child".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Span {
                id: "parent".into(),
                trace_id: "trace_reordered".into(),
                parent_span_id: None,
                name: "parent".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
        ],
    };
    store.import_snapshot(&snapshot)?;
    let tree = store.load_execution_tree("trace_reordered")?.unwrap();
    assert_eq!(tree.roots[0].run.id, "parent");
    assert_eq!(tree.roots[0].children[0].run.id, "child");
    Ok(())
}

#[test]
fn missing_parent_rejection_prevents_partial_import() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    let bad = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_missing_parent".into(),
            app: String::new(),
            name: "missing parent".into(),
            duration_ms: 1,
            status: "failed".into(),
            payload: Payload::default(),
        }],
        spans: vec![Span {
            id: "child".into(),
            trace_id: "trace_missing_parent".into(),
            parent_span_id: Some("does_not_exist".into()),
            name: "child".into(),
            duration_ms: 1,
            status: "failed".into(),
            payload: Payload::default(),
        }],
    };
    assert!(store.import_snapshot(&bad).is_err());
    assert_eq!(count_rows(&db_path, "traces")?, 0);
    assert_eq!(count_rows(&db_path, "spans")?, 0);
    Ok(())
}

#[test]
fn replay_with_changed_status_does_not_overwrite_failed_trace() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    let failed = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_replay".into(),
            app: String::new(),
            name: "same execution".into(),
            duration_ms: 1,
            status: "failed".into(),
            payload: Payload::default(),
        }],
        spans: vec![],
    };
    let ok_replay = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_replay".into(),
            app: String::new(),
            name: "same execution".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![],
    };
    store.import_snapshot(&failed)?;
    assert!(store.import_snapshot(&ok_replay).is_err());
    assert_eq!(
        store.load_trace("trace_replay")?.unwrap().trace.status,
        "failed"
    );
    Ok(())
}

#[test]
fn open_adds_missing_columns_to_existing_databases() -> Result<()> {
    let db_path = temp_db();
    let db = rusqlite::Connection::open(&db_path)?;
    db.execute_batch(
        "CREATE TABLE traces (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL
        );
        CREATE TABLE spans (
            id TEXT PRIMARY KEY,
            trace_id TEXT NOT NULL REFERENCES traces(id),
            parent_span_id TEXT REFERENCES spans(id),
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL
        );",
    )?;
    drop(db);

    let snapshot = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_api".into(),
            app: "api".into(),
            name: "request".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![],
    };
    let mut store = SqliteStore::open(&db_path)?;
    store.import_snapshot(&snapshot)?;
    let traces = store.list_traces(
        50,
        0,
        &TraceFilter {
            app: "api".into(),
            q: String::new(),
            status: String::new(),
        },
    )?;
    assert_eq!(traces.len(), 1);
    assert_eq!(traces[0].app, "api");
    Ok(())
}

#[test]
fn sqlite_config_and_atomic_failure_hold() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    let db = rusqlite::Connection::open(&db_path)?;
    assert_eq!(
        db.query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))?,
        "wal"
    );
    assert_eq!(
        db.query_row("PRAGMA busy_timeout", [], |row| row.get::<_, u64>(0))?,
        5000
    );
    let good: Snapshot = serde_json::from_str(&snapshot_json(1))?;
    store.import_snapshot(&good)?;
    let bad = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_2".into(),
            app: String::new(),
            name: "two".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![Span {
            id: "span_1_root".into(),
            trace_id: "trace_2".into(),
            parent_span_id: None,
            name: "collides".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
    };
    assert!(store.import_snapshot(&bad).is_err());
    assert_eq!(count_rows(&db_path, "traces")?, 1);
    Ok(())
}

#[test]
fn import_is_atomic() -> Result<()> {
    let db_path = temp_db();
    let existing = Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_1".into(),
            app: String::new(),
            name: "one".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        spans: vec![Span {
            id: "span_1".into(),
            trace_id: "trace_1".into(),
            parent_span_id: None,
            name: "root".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
    };
    let colliding_import = Snapshot {
        schema_version: 1,
        traces: vec![
            Trace {
                id: "trace_2".into(),
                app: String::new(),
                name: "two".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Trace {
                id: "trace_3".into(),
                app: String::new(),
                name: "three".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
        ],
        spans: vec![Span {
            id: "span_1".into(),
            trace_id: "trace_2".into(),
            parent_span_id: None,
            name: "collides".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
    };
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&existing)?;
    assert!(store.import_snapshot(&colliding_import).is_err());
    assert_eq!(count_rows(&db_path, "traces")?, 1);
    Ok(())
}

#[test]
fn rejects_parent_from_another_trace() {
    let snapshot = Snapshot {
        schema_version: 1,
        traces: vec![
            Trace {
                id: "trace_1".into(),
                app: String::new(),
                name: "one".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Trace {
                id: "trace_2".into(),
                app: String::new(),
                name: "two".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
        ],
        spans: vec![
            Span {
                id: "span_1".into(),
                trace_id: "trace_1".into(),
                parent_span_id: None,
                name: "root".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            Span {
                id: "span_2".into(),
                trace_id: "trace_2".into(),
                parent_span_id: Some("span_1".into()),
                name: "bad".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
        ],
    };
    assert!(validate_snapshot(&snapshot).is_err());
}

#[test]
fn cli_quickstart_works_end_to_end() -> Result<()> {
    let db_path = temp_db();
    let snapshot_path = std::env::temp_dir().join(format!(
        "pockettrace-snapshot-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&snapshot_path, include_str!("../examples/traces.json"))?;

    pockettrace::cli::ingest_file(&db_path, &snapshot_path)?;

    let listed = pockettrace::cli::list_text(&db_path, &TraceFilter::default())?;
    assert!(listed.contains("trace_backend_write"));

    let found = pockettrace::cli::list_text(
        &db_path,
        &TraceFilter {
            q: "permission".into(),
            ..TraceFilter::default()
        },
    )?;
    assert!(found.contains("trace_backend_write"));
    assert!(!found.contains("trace_bash_rename"));

    let markdown = pockettrace::cli::export_markdown(&db_path, "trace_backend_write")?;
    assert!(markdown.contains("# backend.write-user-cache"));
    assert!(markdown.contains("Trace ID: `trace_backend_write`"));
    assert!(markdown.contains("permission denied"));
    assert!(pockettrace::cli::usage_text().contains("ingest <file>"));
    assert!(pockettrace::cli::usage_text().contains("export <trace-id>"));
    Ok(())
}

fn ordered_spans_snapshot() -> Snapshot {
    let span = |id: &str, parent: Option<&str>| Span {
        id: id.into(),
        trace_id: "trace_order".into(),
        parent_span_id: parent.map(str::to_owned),
        name: format!("step_{id}"),
        duration_ms: 1,
        status: "ok".into(),
        payload: Payload::default(),
    };
    Snapshot {
        schema_version: 1,
        traces: vec![Trace {
            id: "trace_order".into(),
            app: String::new(),
            name: "span order".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload::default(),
        }],
        // Creation order on purpose differs from id order.
        spans: vec![
            span("root", None),
            span("z", Some("root")),
            span("a", Some("root")),
            span("m", Some("root")),
            span("y", Some("z")),
            span("b", Some("z")),
        ],
    }
}

fn names_in_order(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .filter(|word| word.starts_with("step_") || *word == "root")
        .collect()
}

#[test]
fn spans_keep_snapshot_order_across_store_tree_and_export() -> Result<()> {
    let db_path = temp_db();
    let mut store = SqliteStore::open_or_create(&db_path)?;
    store.import_snapshot(&ordered_spans_snapshot())?;

    let loaded = store.load_trace("trace_order")?.unwrap();
    let ids: Vec<_> = loaded.spans.iter().map(|span| span.id.as_str()).collect();
    assert_eq!(ids, ["root", "z", "a", "m", "y", "b"]);

    let expected = [
        "step_root",
        "step_z",
        "step_y",
        "step_b",
        "step_a",
        "step_m",
    ];
    let tree = pockettrace::cli::tree_text(&db_path, "trace_order")?;
    assert_eq!(names_in_order(&tree)[1..], expected[1..]);
    let markdown = pockettrace::cli::export_markdown(&db_path, "trace_order")?;
    let in_markdown: Vec<_> = markdown
        .lines()
        .filter_map(|line| {
            line.split_whitespace()
                .find(|word| word.starts_with("step_"))
        })
        .collect();
    assert_eq!(in_markdown, expected);
    Ok(())
}

#[test]
fn replay_with_reordered_spans_keeps_the_first_order() -> Result<()> {
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&ordered_spans_snapshot())?;
    let mut reordered = ordered_spans_snapshot();
    reordered.spans.reverse();
    store.import_snapshot(&reordered)?;
    let loaded = store.load_trace("trace_order")?.unwrap();
    let ids: Vec<_> = loaded.spans.iter().map(|span| span.id.as_str()).collect();
    assert_eq!(ids, ["root", "z", "a", "m", "y", "b"]);
    Ok(())
}

#[test]
fn spans_keep_snapshot_order_after_delete_all_and_reimport() -> Result<()> {
    let mut store = SqliteStore::open_or_create(&temp_db())?;
    store.import_snapshot(&ordered_spans_snapshot())?;
    store.delete_all()?;
    store.import_snapshot(&ordered_spans_snapshot())?;
    let loaded = store.load_trace("trace_order")?.unwrap();
    let ids: Vec<_> = loaded.spans.iter().map(|span| span.id.as_str()).collect();
    assert_eq!(ids, ["root", "z", "a", "m", "y", "b"]);
    Ok(())
}

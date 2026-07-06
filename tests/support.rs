#![allow(dead_code)]

use std::path::PathBuf;

use anyhow::Result;
use pockettrace::storage::TraceFilter;

pub fn empty_filter() -> TraceFilter {
    TraceFilter {
        app: String::new(),
        q: String::new(),
        status: String::new(),
    }
}

pub fn temp_db() -> PathBuf {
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

pub fn count_rows(db_path: &std::path::Path, table: &str) -> Result<u64> {
    let db = rusqlite::Connection::open(db_path)?;
    Ok(
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })?,
    )
}

pub fn snapshot_json(id: usize) -> String {
    format!(
        r#"{{"schema_version":1,"traces":[{{"id":"trace_{id}","name":"workflow.{id}","duration_ms":1,"status":"ok"}}],"spans":[{{"id":"span_{id}_root","trace_id":"trace_{id}","parent_span_id":null,"name":"root","duration_ms":1,"status":"ok"}},{{"id":"span_{id}_child","trace_id":"trace_{id}","parent_span_id":"span_{id}_root","name":"child","duration_ms":1,"status":"ok"}}]}}"#
    )
}

pub const MULTI_RUN_JSON: &str = include_str!("../examples/multi_run.json");
pub const TRACES_JSON: &str = include_str!("../examples/traces.json");
pub const INVALID_JSON: &str = include_str!("../examples/invalid.json");

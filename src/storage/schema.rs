use anyhow::Result;
use rusqlite::Connection;

pub fn configure_db(db: &Connection) -> Result<()> {
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.pragma_update(None, "busy_timeout", 5000)?;
    Ok(())
}

pub fn init_db(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS traces (
            id TEXT PRIMARY KEY,
            app TEXT NOT NULL DEFAULT '',
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL,
            input TEXT,
            output TEXT,
            attributes TEXT,
            error TEXT,
            source TEXT NOT NULL DEFAULT 'v1'
        );
        CREATE TABLE IF NOT EXISTS spans (
            id TEXT PRIMARY KEY,
            trace_id TEXT NOT NULL REFERENCES traces(id),
            parent_span_id TEXT REFERENCES spans(id),
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL,
            input TEXT,
            output TEXT,
            attributes TEXT,
            error TEXT,
            logical_parent_span_id TEXT,
            start_time_ns INTEGER,
            end_time_ns INTEGER,
            service TEXT NOT NULL DEFAULT ''
        );",
    )?;
    ensure_columns(
        db,
        "traces",
        &[
            ("app", "TEXT NOT NULL DEFAULT ''"),
            ("input", "TEXT"),
            ("output", "TEXT"),
            ("attributes", "TEXT"),
            ("error", "TEXT"),
            ("source", "TEXT NOT NULL DEFAULT 'v1'"),
        ],
    )?;
    ensure_columns(
        db,
        "spans",
        &[
            ("input", "TEXT"),
            ("output", "TEXT"),
            ("attributes", "TEXT"),
            ("error", "TEXT"),
            ("logical_parent_span_id", "TEXT"),
            ("start_time_ns", "INTEGER"),
            ("end_time_ns", "INTEGER"),
            ("service", "TEXT NOT NULL DEFAULT ''"),
        ],
    )?;
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS traces_app_idx ON traces(app);
        CREATE INDEX IF NOT EXISTS spans_trace_id_idx ON spans(trace_id);",
    )?;
    Ok(())
}

fn ensure_columns(db: &Connection, table: &str, required: &[(&str, &str)]) -> Result<()> {
    let columns = db
        .prepare(&format!("PRAGMA table_info({table})"))?
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (column, definition) in required {
        if !columns.iter().any(|existing| existing == column) {
            db.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
                [],
            )?;
        }
    }
    Ok(())
}

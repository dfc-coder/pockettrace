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
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL,
            input TEXT,
            output TEXT,
            attributes TEXT,
            error TEXT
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
            error TEXT
            );
            CREATE INDEX IF NOT EXISTS spans_trace_id_idx ON spans(trace_id);",
    )?;
    ensure_payload_columns(db)
}

fn ensure_payload_columns(db: &Connection) -> Result<()> {
    for table in ["traces", "spans"] {
        let columns = db
            .prepare(&format!("PRAGMA table_info({table})"))?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for column in ["input", "output", "attributes", "error"] {
            if !columns.iter().any(|existing| existing == column) {
                db.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} TEXT"), [])?;
            }
        }
    }
    Ok(())
}

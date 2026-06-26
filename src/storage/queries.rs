use anyhow::Result;
use rusqlite::{params, OptionalExtension};

use crate::domain::{Span, SpanId, StoredTrace, Trace, TraceId};

use super::{import::payload_from_row, SqliteStore};

pub struct TraceSummary {
    pub id: String,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
}

impl SqliteStore {
    pub fn list_traces(&self) -> Result<Vec<TraceSummary>> {
        let mut stmt = self
            .db
            .prepare("SELECT id, name, duration_ms, status FROM traces ORDER BY id")?;
        Ok(stmt
            .query_map([], |row| {
                Ok(TraceSummary {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    duration_ms: row.get(2)?,
                    status: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn load_trace(&self, trace_id: &str) -> Result<Option<StoredTrace>> {
        let trace = self
            .db
            .query_row(
                "SELECT id, name, duration_ms, status, input, output, attributes, error FROM traces WHERE id = ?1",
                [trace_id],
                |row| {
                    Ok(Trace {
                        id: TraceId(row.get(0)?),
                        name: row.get(1)?,
                        duration_ms: row.get(2)?,
                        status: row.get(3)?,
                        payload: payload_from_row(row, 4)?,
                    })
                },
            )
            .optional()?;
        let Some(trace) = trace else {
            return Ok(None);
        };
        let mut stmt = self.db.prepare(
            "SELECT id, trace_id, parent_span_id, name, duration_ms, status, input, output, attributes, error FROM spans WHERE trace_id = ?1 ORDER BY id",
        )?;
        let spans = stmt
            .query_map(params![trace_id], |row| {
                Ok(Span {
                    id: SpanId(row.get(0)?),
                    trace_id: TraceId(row.get(1)?),
                    parent_span_id: row.get::<_, Option<String>>(2)?.map(SpanId),
                    name: row.get(3)?,
                    duration_ms: row.get(4)?,
                    status: row.get(5)?,
                    payload: payload_from_row(row, 6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(StoredTrace { trace, spans }))
    }

    pub fn count_traces(&self) -> Result<u64> {
        Ok(self
            .db
            .query_row("SELECT COUNT(*) FROM traces", [], |row| row.get(0))?)
    }

    pub fn count_spans(&self) -> Result<u64> {
        Ok(self
            .db
            .query_row("SELECT COUNT(*) FROM spans", [], |row| row.get(0))?)
    }

    pub fn count_cross_trace_parents(&self) -> Result<u64> {
        Ok(self.db.query_row(
            "SELECT COUNT(*) FROM spans child JOIN spans parent ON child.parent_span_id = parent.id WHERE child.trace_id != parent.trace_id",
            [],
            |row| row.get(0),
        )?)
    }
}

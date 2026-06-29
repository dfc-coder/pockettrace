use anyhow::Result;
use rusqlite::{params, OptionalExtension};

use crate::domain::{Span, StoredTrace, Trace};

use super::{import::payload_from_row, SqliteStore};

pub struct TraceSummary {
    pub id: String,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
}

impl SqliteStore {
    pub fn list_traces(&self, limit: usize, offset: usize) -> Result<Vec<TraceSummary>> {
        let mut stmt = self.db.prepare(
            "SELECT id, name, duration_ms, status FROM traces ORDER BY rowid DESC LIMIT ?1 OFFSET ?2",
        )?;
        Ok(stmt
            .query_map(params![limit, offset], |row| {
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
                        id: row.get(0)?,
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
                    id: row.get(0)?,
                    trace_id: row.get(1)?,
                    parent_span_id: row.get(2)?,
                    name: row.get(3)?,
                    duration_ms: row.get(4)?,
                    status: row.get(5)?,
                    payload: payload_from_row(row, 6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(StoredTrace { trace, spans }))
    }
}

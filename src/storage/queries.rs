use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use crate::domain::{ExecutionTree, Run, Span, StoredTrace, Trace};

use super::{SqliteStore, import::payload_from_row};

pub struct TraceSummary {
    pub id: String,
    pub app: String,
    pub name: String,
    pub duration_ms: u64,
    pub status: String,
}

#[derive(Default)]
pub struct TraceFilter {
    pub app: String,
    pub q: String,
    pub status: String,
}

fn escape_like(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if matches!(character, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

impl SqliteStore {
    pub fn list_traces(
        &self,
        limit: usize,
        offset: usize,
        filter: &TraceFilter,
    ) -> Result<Vec<TraceSummary>> {
        let like = format!("%{}%", escape_like(&filter.q));
        let mut stmt = self.db.prepare(
            "SELECT id, app, name, duration_ms, status FROM traces
             WHERE (?3 = '' OR app = ?3)
               AND (?4 = '' OR status = ?4)
               AND (?5 = ''
                    OR id LIKE ?6 ESCAPE '\\' OR app LIKE ?6 ESCAPE '\\' OR name LIKE ?6 ESCAPE '\\' OR status LIKE ?6 ESCAPE '\\'
                    OR input LIKE ?6 ESCAPE '\\' OR output LIKE ?6 ESCAPE '\\' OR attributes LIKE ?6 ESCAPE '\\' OR error LIKE ?6 ESCAPE '\\'
                    OR EXISTS (
                        SELECT 1 FROM spans
                        WHERE spans.trace_id = traces.id
                          AND (spans.name LIKE ?6 ESCAPE '\\' OR spans.status LIKE ?6 ESCAPE '\\' OR spans.input LIKE ?6 ESCAPE '\\' OR spans.output LIKE ?6 ESCAPE '\\' OR spans.attributes LIKE ?6 ESCAPE '\\' OR spans.error LIKE ?6 ESCAPE '\\')
                    ))
             ORDER BY rowid DESC LIMIT ?1 OFFSET ?2",
        )?;
        Ok(stmt
            .query_map(
                params![limit, offset, filter.app, filter.status, filter.q, like],
                |row| {
                    Ok(TraceSummary {
                        id: row.get(0)?,
                        app: row.get(1)?,
                        name: row.get(2)?,
                        duration_ms: row.get(3)?,
                        status: row.get(4)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn load_trace(&self, trace_id: &str) -> Result<Option<StoredTrace>> {
        let trace = self
            .db
            .query_row(
                "SELECT id, app, name, duration_ms, status, input, output, attributes, error FROM traces WHERE id = ?1",
                [trace_id],
                |row| {
                    Ok(Trace {
                        id: row.get(0)?,
                        app: row.get(1)?,
                        name: row.get(2)?,
                        duration_ms: row.get(3)?,
                        status: row.get(4)?,
                        payload: payload_from_row(row, 5)?,
                    })
                },
            )
            .optional()?;
        let Some(trace) = trace else {
            return Ok(None);
        };
        // shortcut: order = insertion order (first import wins; SDKs list spans in creation
        // order). Add an explicit start/seq field if non-SDK producers or appending spans to
        // an existing trace become supported.
        let mut stmt = self.db.prepare(
            "SELECT id, trace_id, COALESCE(logical_parent_span_id, parent_span_id), name, duration_ms, status, input, output, attributes, error FROM spans WHERE trace_id = ?1 ORDER BY rowid",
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

    pub fn load_execution_tree(&self, trace_id: &str) -> Result<Option<ExecutionTree>> {
        Ok(self.load_trace(trace_id)?.map(|stored| {
            let runs = stored
                .spans
                .iter()
                .map(|span| Run {
                    id: span.id.clone(),
                    trace_id: span.trace_id.clone(),
                    parent_run_id: span.parent_span_id.clone(),
                    name: span.name.clone(),
                    duration_ms: span.duration_ms,
                    status: span.status.clone(),
                    payload: span.payload.clone(),
                })
                .collect();
            ExecutionTree::from_stored_trace(stored.trace, runs)
        }))
    }
}

use anyhow::Result;
use rusqlite::params;
use serde_json::Value;
use std::fmt;

use crate::{
    domain::{Payload, Snapshot, validate_snapshot},
    render::single_line,
};

use super::SqliteStore;

#[derive(Debug)]
pub struct ConflictError(String);

impl ConflictError {
    fn trace(id: &str) -> Self {
        Self(format!("conflicting trace id: {}", single_line(id)))
    }

    fn span(id: &str) -> Self {
        Self(format!("conflicting span id: {}", single_line(id)))
    }
}

impl fmt::Display for ConflictError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ConflictError {}

impl SqliteStore {
    pub fn import_snapshot(&mut self, snapshot: &Snapshot) -> Result<()> {
        validate_snapshot(snapshot)?;
        self.import_validated_snapshot(snapshot)
    }

    pub(crate) fn import_validated_snapshot(&mut self, snapshot: &Snapshot) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        for trace in &snapshot.traces {
            let input = json_text(&trace.payload.input)?;
            let output = json_text(&trace.payload.output)?;
            let attributes = json_text(&trace.payload.attributes)?;
            let error = json_text(&trace.payload.error)?;
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO traces (id, app, name, duration_ms, status, input, output, attributes, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    trace.id.as_str(),
                    trace.app.as_str(),
                    trace.name.as_str(),
                    trace.duration_ms,
                    trace.status.as_str(),
                    input,
                    output,
                    attributes,
                    error,
                ],
            )?;
            if inserted == 0 {
                let matches_existing: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM traces WHERE id = ?1 AND source = 'v1' AND app = ?2 AND name = ?3 AND duration_ms = ?4 AND status = ?5 AND input IS ?6 AND output IS ?7 AND attributes IS ?8 AND error IS ?9)",
                    params![
                        trace.id.as_str(),
                        trace.app.as_str(),
                        trace.name.as_str(),
                        trace.duration_ms,
                        trace.status.as_str(),
                        input,
                        output,
                        attributes,
                        error,
                    ],
                    |row| row.get(0),
                )?;
                if !matches_existing {
                    return Err(ConflictError::trace(&trace.id).into());
                }
            }
        }

        for span in &snapshot.spans {
            let input = json_text(&span.payload.input)?;
            let output = json_text(&span.payload.output)?;
            let attributes = json_text(&span.payload.attributes)?;
            let error = json_text(&span.payload.error)?;
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO spans (id, trace_id, parent_span_id, name, duration_ms, status, input, output, attributes, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    span.id.as_str(),
                    span.trace_id.as_str(),
                    span.parent_span_id.as_deref(),
                    span.name.as_str(),
                    span.duration_ms,
                    span.status.as_str(),
                    input,
                    output,
                    attributes,
                    error,
                ],
            )?;
            if inserted == 0 {
                let matches_existing: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM spans JOIN traces ON traces.id = spans.trace_id WHERE spans.id = ?1 AND traces.source = 'v1' AND spans.trace_id = ?2 AND spans.parent_span_id IS ?3 AND spans.name = ?4 AND spans.duration_ms = ?5 AND spans.status = ?6 AND spans.input IS ?7 AND spans.output IS ?8 AND spans.attributes IS ?9 AND spans.error IS ?10)",
                    params![
                        span.id.as_str(),
                        span.trace_id.as_str(),
                        span.parent_span_id.as_deref(),
                        span.name.as_str(),
                        span.duration_ms,
                        span.status.as_str(),
                        input,
                        output,
                        attributes,
                        error,
                    ],
                    |row| row.get(0),
                )?;
                if !matches_existing {
                    return Err(ConflictError::span(&span.id).into());
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn json_text(value: &Option<Value>) -> Result<Option<String>> {
    value
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(Into::into)
}

pub(super) fn payload_from_row(
    row: &rusqlite::Row<'_>,
    offset: usize,
) -> rusqlite::Result<Payload> {
    Ok(Payload {
        input: json_value(row.get(offset)?),
        output: json_value(row.get(offset + 1)?),
        attributes: json_value(row.get(offset + 2)?),
        error: json_value(row.get(offset + 3)?),
    })
}

fn json_value(text: Option<String>) -> Option<Value> {
    text.and_then(|text| serde_json::from_str(&text).ok())
}

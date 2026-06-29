use anyhow::Result;
use rusqlite::params;
use serde_json::Value;

use crate::domain::{Payload, Snapshot};

use super::SqliteStore;

impl SqliteStore {
    pub fn import_snapshot(&mut self, snapshot: &Snapshot) -> Result<()> {
        let tx = self.db.transaction()?;
        for trace in &snapshot.traces {
            tx.execute(
                "INSERT INTO traces (id, name, duration_ms, status, input, output, attributes, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    trace.id.as_str(),
                    trace.name.as_str(),
                    trace.duration_ms,
                    trace.status.as_str(),
                    json_text(&trace.payload.input)?,
                    json_text(&trace.payload.output)?,
                    json_text(&trace.payload.attributes)?,
                    json_text(&trace.payload.error)?,
                ],
            )?;
        }
        for span in &snapshot.spans {
            tx.execute(
                "INSERT INTO spans (id, trace_id, parent_span_id, name, duration_ms, status, input, output, attributes, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    span.id.as_str(),
                    span.trace_id.as_str(),
                    span.parent_span_id.as_deref(),
                    span.name.as_str(),
                    span.duration_ms,
                    span.status.as_str(),
                    json_text(&span.payload.input)?,
                    json_text(&span.payload.output)?,
                    json_text(&span.payload.attributes)?,
                    json_text(&span.payload.error)?,
                ],
            )?;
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

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use rusqlite::{OptionalExtension, TransactionBehavior, params};

use super::SqliteStore;
use crate::{
    config::{MAX_SPAN_DEPTH, MAX_SPANS},
    otlp::OtlpSpan,
};

type ExistingOtlpSpan = (
    String,
    Option<String>,
    String,
    String,
    Option<i64>,
    Option<i64>,
    String,
    Option<String>,
);

#[derive(Debug)]
pub(crate) struct InvalidOtlpBatch;

impl std::fmt::Display for InvalidOtlpBatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid or conflicting OTLP batch")
    }
}

impl std::error::Error for InvalidOtlpBatch {}

impl SqliteStore {
    pub(crate) fn import_otlp_spans(&mut self, spans: &[OtlpSpan]) -> Result<bool> {
        if spans.is_empty() {
            return Ok(false);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut changed_traces = HashSet::new();
        for span in spans {
            let trace_id = format!("otlp:{}", span.trace_id);
            let span_id = format!("{}:{}", trace_id, span.span_id);
            let trace_owner: Option<String> = tx
                .query_row(
                    "SELECT source FROM traces WHERE id=?1",
                    [&trace_id],
                    |row| row.get(0),
                )
                .optional()?;
            if trace_owner.as_deref().is_some_and(|owner| owner != "otlp") {
                return Err(InvalidOtlpBatch.into());
            }
            if trace_owner.is_none() {
                tx.execute("INSERT INTO traces (id, app, name, duration_ms, status, source) VALUES (?1, ?2, ?3, 0, 'unknown', 'otlp')", params![trace_id, span.service, span.name])?;
            }
            let attributes = {
                let mut object = serde_json::Map::new();
                if let Some(method) = &span.method {
                    object.insert(
                        "http.request.method".into(),
                        serde_json::Value::String(method.clone()),
                    );
                }
                if let Some(code) = span.response_code {
                    object.insert(
                        "http.response.status_code".into(),
                        serde_json::Value::Number(code.into()),
                    );
                }
                if let Some(route) = &span.route {
                    object.insert(
                        "http.route".into(),
                        serde_json::Value::String(route.clone()),
                    );
                }
                if let Some(error_type) = &span.error_type {
                    object.insert(
                        "error.type".into(),
                        serde_json::Value::String(error_type.clone()),
                    );
                }
                (!object.is_empty()).then(|| serde_json::Value::Object(object).to_string())
            };
            let existing: Option<ExistingOtlpSpan> = tx.query_row(
                "SELECT trace_id, logical_parent_span_id, name, status, start_time_ns, end_time_ns, service, attributes FROM spans WHERE id=?1",
                [&span_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?)),
            ).optional()?;
            let parent = span
                .parent_span_id
                .as_ref()
                .map(|id| format!("{}:{}", trace_id, id));
            if let Some((owner, parent_id, name, status, start, end, service, stored_attributes)) =
                existing
            {
                if owner != trace_id
                    || parent_id != parent
                    || name != span.name
                    || status != span.status
                    || start != Some(span.start_ns)
                    || end != Some(span.end_ns)
                    || service != span.service
                    || stored_attributes != attributes
                {
                    return Err(InvalidOtlpBatch.into());
                }
                continue;
            }
            tx.execute("INSERT INTO spans (id, trace_id, parent_span_id, logical_parent_span_id, name, duration_ms, status, start_time_ns, end_time_ns, service, attributes) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)", params![span_id, trace_id, parent, span.name, (span.end_ns - span.start_ns) / 1_000_000, span.status, span.start_ns, span.end_ns, span.service, attributes])?;
            changed_traces.insert(trace_id);
        }
        let changed = !changed_traces.is_empty();
        for id in changed_traces {
            let mut rows = tx.prepare("SELECT id, logical_parent_span_id, start_time_ns, end_time_ns, status, name, service FROM spans WHERE trace_id=?1 LIMIT ?2")?;
            let items = rows
                .query_map(params![&id, MAX_SPANS as i64 + 1], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if items.len() > MAX_SPANS {
                return Err(InvalidOtlpBatch.into());
            }
            validate_parents(
                items
                    .iter()
                    .map(|(id, parent, ..)| (id.as_str(), parent.as_deref())),
            )?;
            let min = items.iter().map(|span| span.2).min().unwrap_or(0);
            let max = items.iter().map(|span| span.3).max().unwrap_or(0);
            let status = if items.iter().any(|span| span.4 == "failed") {
                "failed"
            } else if items.iter().any(|span| span.4 == "ok") {
                "ok"
            } else {
                "unknown"
            };
            let first = items
                .iter()
                .min_by_key(|span| (span.1.is_some(), span.2, span.0.as_str()))
                .expect("a changed trace has at least one span");
            tx.execute(
                "UPDATE traces SET app=?2, name=?3, duration_ms=?4, status=?5 WHERE id=?1",
                params![id, first.6, first.5, (max - min) / 1_000_000, status],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }
}

fn validate_parents<'a>(links: impl Iterator<Item = (&'a str, Option<&'a str>)>) -> Result<()> {
    let parents: HashMap<_, _> = links.collect();
    // A missing depth marks a span on the current walk. Memoized depths keep this linear.
    let mut depth = HashMap::<&str, Option<usize>>::with_capacity(parents.len());
    let mut path = Vec::new();
    for &id in parents.keys() {
        let mut current = Some(id);
        let mut prefix = 0;
        while let Some(at) = current {
            let Some(parent) = parents.get(at) else {
                break;
            };
            if let Some(stored) = depth.get(at) {
                prefix = stored.ok_or(InvalidOtlpBatch)?;
                break;
            }
            depth.insert(at, None::<usize>);
            path.push(at);
            if path.len() > MAX_SPAN_DEPTH {
                return Err(InvalidOtlpBatch.into());
            }
            current = *parent;
        }
        if prefix + path.len() > MAX_SPAN_DEPTH {
            return Err(InvalidOtlpBatch.into());
        }
        for (i, at) in path.drain(..).rev().enumerate() {
            depth.insert(at, Some(prefix + i + 1));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(name: &str) -> OtlpSpan {
        OtlpSpan {
            trace_id: "01010101010101010101010101010101".into(),
            span_id: "0202020202020202".into(),
            parent_span_id: None,
            name: name.into(),
            start_ns: 1_000_000,
            end_ns: 2_000_000,
            status: "ok",
            service: "svc".into(),
            method: None,
            response_code: None,
            route: None,
            error_type: None,
        }
    }

    #[test]
    fn late_parent_resolves_and_a_cycle_rolls_back_the_batch() {
        let path = crate::testing::temp_db();
        let mut store = SqliteStore::open_or_create(&path).unwrap();
        let mut child = span("child");
        let mut parent = span("parent");
        parent.span_id = "0303030303030303".into();
        child.parent_span_id = Some(parent.span_id.clone());
        store.import_otlp_spans(&[child.clone()]).unwrap();
        let trace_id = format!("otlp:{}", child.trace_id);
        let stored = store.load_trace(&trace_id).unwrap().unwrap();
        assert_eq!(stored.spans.len(), 1);
        assert_eq!(stored.trace.name, "child");
        parent.parent_span_id = Some(child.span_id.clone());
        assert!(
            store
                .import_otlp_spans(&[parent.clone()])
                .unwrap_err()
                .is::<InvalidOtlpBatch>()
        );
        assert_eq!(store.load_trace(&trace_id).unwrap().unwrap().spans.len(), 1);
        parent.parent_span_id = None;
        store.import_otlp_spans(&[parent]).unwrap();
        let tree = store.load_execution_tree(&trace_id).unwrap().unwrap();
        assert_eq!(tree.trace.name, "parent");
        assert_eq!(tree.roots[0].children[0].run.name, "child");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn route_and_error_type_persist_and_changed_replay_rolls_back() {
        let path = crate::testing::temp_db();
        let mut store = SqliteStore::open_or_create(&path).unwrap();
        let mut original = span("root");
        original.route = Some("/demo/<item_id>".into());
        original.error_type = Some("500".into());

        assert!(store.import_otlp_spans(&[original.clone()]).unwrap());
        assert!(!store.import_otlp_spans(&[original.clone()]).unwrap());
        let stored_attributes: String = store
            .db
            .query_row("SELECT attributes FROM spans LIMIT 1", [], |row| row.get(0))
            .unwrap();
        let attributes: serde_json::Value = serde_json::from_str(&stored_attributes).unwrap();
        assert_eq!(attributes["http.route"], "/demo/<item_id>");
        assert_eq!(attributes["error.type"], "500");

        let mut changed = original;
        changed.route = Some("/different/<item_id>".into());
        assert!(store.import_otlp_spans(&[changed]).is_err());
        let count: i64 = store
            .db
            .query_row("SELECT count(*) FROM spans", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        let attributes_after_conflict: String = store
            .db
            .query_row("SELECT attributes FROM spans LIMIT 1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(attributes_after_conflict, stored_attributes);
        let _ = std::fs::remove_file(path);
    }
}

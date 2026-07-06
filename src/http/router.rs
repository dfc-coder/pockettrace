use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use anyhow::Result;

use crate::{
    domain::{Snapshot, validate_snapshot},
    storage::{SqliteStore, TraceFilter},
};

use super::{
    events,
    request::{HttpRequest, RequestError, read_request},
    response::write_response,
    ui,
};

const TRACE_PAGE_SIZE: usize = 50;

pub(crate) fn handle_connection(
    mut stream: std::net::TcpStream,
    db_path: &Path,
    shutdown: &Arc<AtomicBool>,
) -> Result<()> {
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(RequestError::Closed) => return Ok(()),
        Err(RequestError::PayloadTooLarge) => {
            return write_response(
                &mut stream,
                "413 Payload Too Large",
                "text/plain; charset=utf-8",
                "payload too large\n",
            );
        }
        Err(RequestError::Bad(reason)) => {
            eprintln!("bad request: {reason}");
            return write_response(
                &mut stream,
                "400 Bad Request",
                "text/plain; charset=utf-8",
                "bad request\n",
            );
        }
    };

    if let Some(host) = request.header("host")
        && !matches!(host, "localhost:4319" | "127.0.0.1:4319")
    {
        eprintln!("security rejection: invalid host");
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            "forbidden\n",
        );
    }

    if let Some(origin) = request.header("origin")
        && !matches!(origin, "http://localhost:4319" | "http://127.0.0.1:4319")
    {
        eprintln!("security rejection: invalid origin");
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            "forbidden\n",
        );
    }

    if request.method == "POST" && request.path == "/api/snapshots" {
        let content_type = request
            .header("content-type")
            .map(|content_type| content_type.to_ascii_lowercase());
        if !matches!(
            content_type.as_deref(),
            Some("application/json" | "application/json; charset=utf-8")
        ) {
            eprintln!("ingest rejected: unsupported media type");
            return write_response(
                &mut stream,
                "415 Unsupported Media Type",
                "text/plain; charset=utf-8",
                "unsupported media type\n",
            );
        }
    }

    if request.method == "POST" && request.path == "/api/shutdown" {
        shutdown.store(true, Ordering::Relaxed);
        return write_response(
            &mut stream,
            "200 OK",
            "text/plain; charset=utf-8",
            "shutting down\n",
        );
    }

    if request.method == "GET" && request.path == "/api/events" {
        return events::write_event_stream(stream, events::subscribe());
    }

    if request.method == "POST" && request.path == "/api/snapshots" {
        match serde_json::from_slice::<Snapshot>(&request.body) {
            Ok(snapshot) if validate_snapshot(&snapshot).is_ok() => {}
            _ => {
                eprintln!("ingest rejected: invalid snapshot");
                return write_response(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    "bad request\n",
                );
            }
        }
    }

    match route(&request, db_path) {
        Ok((status, content_type, body)) => {
            write_response(&mut stream, status, content_type, &body)
        }
        Err(_) => write_response(
            &mut stream,
            "500 Internal Server Error",
            "text/plain; charset=utf-8",
            "internal server error\n",
        ),
    }
}

fn route(request: &HttpRequest, db_path: &Path) -> Result<(&'static str, &'static str, String)> {
    let (path, query) = split_path_query(&request.path);
    match (request.method.as_str(), path) {
        ("GET", "/health") => Ok(("200 OK", "text/plain; charset=utf-8", "ok\n".into())),
        ("GET", "/") => {
            let page = page_number(query);
            let filter = trace_filter(query);
            let (traces, has_next) = paged_traces(db_path, page, &filter)?;
            Ok((
                "200 OK",
                "text/html; charset=utf-8",
                ui::render_index_page(&traces, page, has_next, &filter),
            ))
        }
        ("POST", "/api/snapshots") => {
            import_snapshot_body_at(&request.body, db_path)?;
            eprintln!("ingest accepted: /api/snapshots");
            events::broadcast_trace_update();
            Ok(("200 OK", "text/plain; charset=utf-8", "ok\n".into()))
        }
        ("GET", "/partials/traces") => {
            let page = page_number(query);
            let filter = trace_filter(query);
            let (traces, has_next) = paged_traces(db_path, page, &filter)?;
            Ok((
                "200 OK",
                "text/html; charset=utf-8",
                ui::render_trace_list(&traces, page, has_next, &filter),
            ))
        }
        ("GET", "/assets/app.css") => Ok(("200 OK", "text/css; charset=utf-8", ui::APP_CSS.into())),
        ("GET", "/assets/app.js") => Ok((
            "200 OK",
            "application/javascript; charset=utf-8",
            ui::APP_JS.into(),
        )),
        _ if request.method == "GET" && path.starts_with("/traces/") => {
            let store = SqliteStore::open(db_path)?;
            match store.load_trace(&path[8..])? {
                Some(trace) => Ok((
                    "200 OK",
                    "text/html; charset=utf-8",
                    ui::render_trace_page(&trace)?,
                )),
                None => Ok((
                    "404 Not Found",
                    "text/plain; charset=utf-8",
                    "not found\n".into(),
                )),
            }
        }
        _ => Ok((
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            "method not allowed\n".into(),
        )),
    }
}

fn paged_traces(
    db_path: &Path,
    page: usize,
    filter: &TraceFilter,
) -> Result<(Vec<crate::storage::TraceSummary>, bool)> {
    let store = SqliteStore::open(db_path)?;
    let offset = page.saturating_sub(1).saturating_mul(TRACE_PAGE_SIZE);
    let mut items = store.list_traces(TRACE_PAGE_SIZE + 1, offset, filter)?;
    let has_next = items.len() > TRACE_PAGE_SIZE;
    items.truncate(TRACE_PAGE_SIZE);
    Ok((items, has_next))
}

fn split_path_query(path: &str) -> (&str, Option<&str>) {
    path.split_once('?')
        .map_or((path, None), |(path, query)| (path, Some(query)))
}

fn page_number(query: Option<&str>) -> usize {
    query_value(query, "page")
        .and_then(|page| page.parse().ok())
        .filter(|page| *page > 0)
        .unwrap_or(1)
}

fn trace_filter(query: Option<&str>) -> TraceFilter {
    let app = query_value(query, "app")
        .unwrap_or_default()
        .trim()
        .to_string();
    let q = query_value(query, "q")
        .unwrap_or_default()
        .trim()
        .to_string();
    let status = match query_value(query, "status").as_deref() {
        Some("ok" | "failed" | "running" | "unknown") => query_value(query, "status").unwrap(),
        _ => String::new(),
    };
    TraceFilter { app, q, status }
}

fn query_value(query: Option<&str>, key: &str) -> Option<String> {
    query.and_then(|query| {
        query.split('&').find_map(|part| {
            let (name, value) = part.split_once('=')?;
            (name == key).then(|| url_decode(value))
        })
    })
}

fn url_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = String::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(' '),
            b'%' if index + 2 < bytes.len() => {
                if let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3])
                    && let Ok(byte) = u8::from_str_radix(hex, 16)
                {
                    out.push(byte as char);
                    index += 3;
                    continue;
                }
                out.push('%');
            }
            byte => out.push(byte as char),
        }
        index += 1;
    }
    out
}

pub(crate) fn import_snapshot_body_at(body: &[u8], db_path: &Path) -> Result<()> {
    let snapshot: Snapshot = serde_json::from_slice(body)?;
    validate_snapshot(&snapshot)?;
    let mut store = SqliteStore::open_or_create(db_path)?;
    store.import_snapshot(&snapshot)
}

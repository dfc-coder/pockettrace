use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use anyhow::Result;

use crate::{
    domain::{Snapshot, validate_snapshot},
    storage::SqliteStore,
};

use super::{
    events,
    request::{HttpRequest, RequestError, read_request},
    response::write_response,
    security::{RequestRejection, validate_request},
    ui,
};

const TRACE_PAGE_SIZE: usize = 50;

pub fn handle_connection(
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

    if let Err(rejection) = validate_request(&request) {
        return match rejection {
            RequestRejection::Forbidden => write_response(
                &mut stream,
                "403 Forbidden",
                "text/plain; charset=utf-8",
                "forbidden\n",
            ),
            RequestRejection::UnsupportedMediaType => write_response(
                &mut stream,
                "415 Unsupported Media Type",
                "text/plain; charset=utf-8",
                "unsupported media type\n",
            ),
        };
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
        ("GET", "/") => {
            let page = page_number(query);
            let traces = paged_traces(db_path, page)?;
            Ok((
                "200 OK",
                "text/html; charset=utf-8",
                ui::render_index_page(&traces.items, page, traces.has_next),
            ))
        }
        ("POST", "/api/snapshots") => {
            import_snapshot_body_at(&request.body, db_path)?;
            events::broadcast_trace_update();
            Ok(("200 OK", "text/plain; charset=utf-8", "ok\n".into()))
        }
        ("GET", "/partials/traces") => {
            let page = page_number(query);
            let traces = paged_traces(db_path, page)?;
            Ok((
                "200 OK",
                "text/html; charset=utf-8",
                ui::render_trace_list(&traces.items, page, traces.has_next),
            ))
        }
        ("GET", "/assets/app.css") => Ok(("200 OK", "text/css; charset=utf-8", ui::APP_CSS.into())),
        ("GET", "/assets/app.js") => Ok((
            "200 OK",
            "application/javascript; charset=utf-8",
            ui::APP_JS.into(),
        )),
        ("GET", "/examples/event-loop") => Ok((
            "200 OK",
            "text/html; charset=utf-8",
            include_str!("../../examples/javascript/eventLoop.html").into(),
        )),
        ("GET", "/examples/event-loop.js") => Ok((
            "200 OK",
            "application/javascript; charset=utf-8",
            include_str!("../../examples/javascript/eventLoop.js").into(),
        )),
        ("GET", "/examples/pockettrace.js") => Ok((
            "200 OK",
            "application/javascript; charset=utf-8",
            include_str!("../../examples/javascript/pockettrace.js").into(),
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

struct TracePage {
    items: Vec<crate::storage::TraceSummary>,
    has_next: bool,
}

fn paged_traces(db_path: &Path, page: usize) -> Result<TracePage> {
    let store = SqliteStore::open(db_path)?;
    let offset = page.saturating_sub(1).saturating_mul(TRACE_PAGE_SIZE);
    let mut items = store.list_traces(TRACE_PAGE_SIZE + 1, offset)?;
    let has_next = items.len() > TRACE_PAGE_SIZE;
    items.truncate(TRACE_PAGE_SIZE);
    Ok(TracePage { items, has_next })
}

fn split_path_query(path: &str) -> (&str, Option<&str>) {
    path.split_once('?')
        .map_or((path, None), |(path, query)| (path, Some(query)))
}

fn page_number(query: Option<&str>) -> usize {
    query
        .and_then(|query| query.split('&').find_map(|part| part.strip_prefix("page=")))
        .and_then(|page| page.parse().ok())
        .filter(|page| *page > 0)
        .unwrap_or(1)
}

pub fn import_snapshot_body_at(body: &[u8], db_path: &Path) -> Result<()> {
    let snapshot: Snapshot = serde_json::from_slice(body)?;
    validate_snapshot(&snapshot)?;
    let mut store = SqliteStore::open_or_create(db_path)?;
    store.import_snapshot(&snapshot)
}

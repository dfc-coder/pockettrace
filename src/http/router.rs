use std::net::SocketAddr;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Result, bail};

use crate::{
    domain::{Snapshot, validate_snapshot},
    storage::{ConflictError, SqliteStore, TraceFilter},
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
    bind_address: SocketAddr,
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

    let (request_path, _) = split_path_query(&request.path);
    if let Some(host) = request.header("host")
        && !host_allowed(host, bind_address)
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
        && !origin_allowed(origin, bind_address)
    {
        eprintln!("security rejection: invalid origin");
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            "forbidden\n",
        );
    }

    if matches!(
        request.header("sec-fetch-site"),
        Some("cross-site" | "same-site")
    ) {
        eprintln!("security rejection: cross-site request");
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            "forbidden\n",
        );
    }

    if request.method == "POST" && request_path == "/api/snapshots" {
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

    if request.method == "POST" && request_path == "/api/shutdown" {
        let response = write_response(
            &mut stream,
            "200 OK",
            "text/plain; charset=utf-8",
            "shutting down\n",
        );
        // Answer first: the wake-up lets the main thread exit the process.
        shutdown.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(bind_address);
        return response;
    }

    if request.method == "GET" && request_path == "/api/events" {
        let Some(subscription) = events::subscribe() else {
            return write_response(
                &mut stream,
                "503 Service Unavailable",
                "text/plain; charset=utf-8",
                "live updates unavailable\n",
            );
        };
        return events::write_event_stream(stream, subscription);
    }

    let snapshot = if request.method == "POST" && request_path == "/api/snapshots" {
        let parsed = serde_json::from_slice::<Snapshot>(&request.body);
        let snapshot = match parsed {
            Ok(snapshot) => snapshot,
            Err(err) => {
                eprintln!("ingest rejected: invalid snapshot");
                return write_response(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    &format!("bad request: {}\n", parse_reason(&err)),
                );
            }
        };
        if let Err(err) = validate_snapshot(&snapshot) {
            eprintln!("ingest rejected: invalid snapshot");
            return write_response(
                &mut stream,
                "400 Bad Request",
                "text/plain; charset=utf-8",
                &format!("bad request: {}\n", reason(&err.to_string())),
            );
        }
        Some(snapshot)
    } else {
        None
    };

    match route(&request, db_path, snapshot.as_ref()) {
        Ok((status, content_type, body)) => {
            write_response(&mut stream, status, content_type, &body)
        }
        Err(err) if err.downcast_ref::<ConflictError>().is_some() => write_response(
            &mut stream,
            "409 Conflict",
            "text/plain; charset=utf-8",
            &format!("conflict: {}\n", reason(&err.to_string())),
        ),
        Err(err) => {
            eprintln!("request failed: {err:#}");
            write_response(
                &mut stream,
                "500 Internal Server Error",
                "text/plain; charset=utf-8",
                "internal server error\n",
            )
        }
    }
}

fn parse_reason(error: &serde_json::Error) -> String {
    let message = error.to_string();
    let sanitized = ["invalid type: ", "invalid value: "]
        .iter()
        .find_map(|prefix| message.strip_prefix(prefix).map(|rest| (*prefix, rest)))
        .map(|(prefix, rest)| {
            let ending = rest
                .rfind(", expected ")
                .map(|index| &rest[index..])
                .unwrap_or("");
            format!("{}{}", prefix.trim_end_matches(": "), ending)
        })
        .unwrap_or(message);
    reason(&sanitized)
}

fn reason(message: &str) -> String {
    message
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .map(|character| {
            if character.is_control() || crate::render::is_invisible_format(character) {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .trim()
        .chars()
        .take(200)
        .collect()
}

fn host_allowed(host: &str, bind_address: SocketAddr) -> bool {
    if bind_address.ip().is_loopback() {
        return host == bind_address.to_string()
            || ["localhost", "127.0.0.1", "[::1]"]
                .iter()
                .any(|name| host == port_host(name, bind_address.port()));
    }
    false
}

fn origin_allowed(origin: &str, bind_address: SocketAddr) -> bool {
    origin
        .strip_prefix("http://")
        .is_some_and(|host| host_allowed(host, bind_address))
}

fn port_host(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

fn route(
    request: &HttpRequest,
    db_path: &Path,
    snapshot: Option<&Snapshot>,
) -> Result<(&'static str, &'static str, String)> {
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
            let Some(snapshot) = snapshot else {
                bail!("validated snapshot missing before import");
            };
            let mut store = SqliteStore::open_or_create(db_path)?;
            store.import_validated_snapshot(snapshot)?;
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
        ("GET", "/assets/theme.js") => Ok((
            "200 OK",
            "application/javascript; charset=utf-8",
            ui::THEME_JS.into(),
        )),
        ("GET", "/assets/app.css") => Ok(("200 OK", "text/css; charset=utf-8", ui::APP_CSS.into())),
        ("GET", "/assets/app.js") => Ok((
            "200 OK",
            "application/javascript; charset=utf-8",
            ui::APP_JS.into(),
        )),
        ("GET", "/assets/graph.js") => Ok((
            "200 OK",
            "application/javascript; charset=utf-8",
            ui::GRAPH_JS.into(),
        )),
        ("GET", "/assets/graph.css") => {
            Ok(("200 OK", "text/css; charset=utf-8", ui::GRAPH_CSS.into()))
        }
        _ if request.method == "GET" && path.starts_with("/traces/") => {
            let raw_id = &path[8..];
            let (raw_id, graph) = raw_id
                .strip_suffix("/graph")
                .map_or((raw_id, false), |id| (id, true));
            let Some(trace_id) = url_decode(raw_id, false) else {
                return Ok((
                    "404 Not Found",
                    "text/plain; charset=utf-8",
                    "not found\n".into(),
                ));
            };
            let store = SqliteStore::open(db_path)?;
            match store.load_trace(&trace_id)? {
                Some(trace) => Ok((
                    "200 OK",
                    "text/html; charset=utf-8",
                    if graph {
                        ui::render_graph_page(&trace)?
                    } else {
                        ui::render_trace_page(&trace)?
                    },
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
        .and_then(|page| page.parse::<usize>().ok())
        .map(|page| page.min(1_000_000))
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
            (name == key).then(|| url_decode(value, true).unwrap_or_else(|| value.to_owned()))
        })
    })
}

fn url_decode(value: &str, plus_as_space: bool) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' if plus_as_space => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let high = hex_digit(bytes[index + 1])?;
                let low = hex_digit(bytes[index + 2])?;
                out.push(high * 16 + low);
                index += 3;
            }
            b'%' => return None,
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{host_allowed, origin_allowed, url_decode};

    #[test]
    fn configured_loopback_host_and_origin_are_allowed() {
        let address = "127.0.0.1:4320".parse().unwrap();
        assert!(host_allowed("127.0.0.1:4320", address));
        assert!(host_allowed("localhost:4320", address));
        assert!(origin_allowed("http://127.0.0.1:4320", address));
        assert!(origin_allowed("http://localhost:4320", address));
        assert!(!host_allowed("example.test:4320", address));
        assert!(!origin_allowed("http://example.test:4320", address));
    }

    #[test]
    fn bound_loopback_alias_uses_its_actual_ip() {
        let address = "127.0.0.2:4320".parse().unwrap();
        assert!(host_allowed("127.0.0.2:4320", address));
        assert!(origin_allowed("http://127.0.0.2:4320", address));
        assert!(!host_allowed("127.0.0.2:4321", address));
    }

    #[test]
    fn configured_non_loopback_has_no_allowed_hosts_or_origins() {
        let address = "192.0.2.10:4320".parse().unwrap();
        assert!(!host_allowed("192.0.2.10:4320", address));
        assert!(!host_allowed("127.0.0.1:4319", address));
        assert!(!origin_allowed("http://192.0.2.10:4320", address));
        assert!(!origin_allowed("http://localhost:4319", address));
    }

    #[test]
    fn url_decoding_preserves_utf8_and_rejects_invalid_path_encoding() {
        assert_eq!(
            url_decode("revisi%C3%B3n", true).as_deref(),
            Some("revisión")
        );
        assert_eq!(url_decode("run%20%2343", false).as_deref(), Some("run #43"));
        assert_eq!(url_decode("a+b", true).as_deref(), Some("a b"));
        assert_eq!(url_decode("a+b", false).as_deref(), Some("a+b"));
        assert!(url_decode("%ff", false).is_none());
        assert!(url_decode("%q", false).is_none());
    }
}

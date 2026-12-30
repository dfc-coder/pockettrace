use std::net::SocketAddr;
use std::path::Path;

use anyhow::{Result, bail};

use crate::{
    config,
    domain::{Snapshot, validate_snapshot},
    otlp::{self, DecodeError},
    storage::{ConflictError, InvalidOtlpBatch, SqliteStore, TraceFilter},
};

use super::{events, request::HttpRequest, ui};

const TRACE_PAGE_SIZE: usize = 50;

pub(crate) struct DispatchResponse {
    pub status: &'static str,
    pub content_type: &'static str,
    pub body: String,
    pub raw_body: Option<Vec<u8>>,
    pub shutdown: bool,
    pub events: Option<events::Subscription>,
}

fn otlp_bytes(status: &'static str, code: i32) -> DispatchResponse {
    use prost::Message;
    let encoded = if code == 0 {
        otlp::ExportTraceServiceResponse::default().encode_to_vec()
    } else {
        otlp::error_body(code)
    };
    DispatchResponse {
        status,
        content_type: config::OTLP_CONTENT_TYPE,
        body: String::new(),
        raw_body: Some(encoded),
        shutdown: false,
        events: None,
    }
}

pub(crate) fn otlp_error(status: &'static str, code: i32) -> DispatchResponse {
    otlp_bytes(status, code)
}

fn dispatch_otlp(request: HttpRequest, db_path: &Path) -> DispatchResponse {
    let encoding = request.header("content-encoding").unwrap_or("identity");
    let spans = match otlp::decode_body(&request.body, encoding.eq_ignore_ascii_case("gzip")) {
        Ok(spans) => spans,
        Err(DecodeError::TooLarge) => return otlp_error("413 Payload Too Large", 8),
        Err(DecodeError::Invalid(_)) => return otlp_error("400 Bad Request", 3),
    };
    if spans.is_empty() {
        return otlp_bytes("200 OK", 0);
    }
    let mut store = match SqliteStore::open(db_path) {
        Ok(store) => store,
        Err(error) => return otlp_storage_error(&error),
    };
    match store.import_otlp_spans(&spans) {
        Ok(changed) => {
            if changed {
                events::broadcast_trace_update();
            }
            otlp_bytes("200 OK", 0)
        }
        Err(error) => otlp_storage_error(&error),
    }
}

fn otlp_storage_error(error: &anyhow::Error) -> DispatchResponse {
    if error.is::<InvalidOtlpBatch>() {
        return otlp_error("400 Bad Request", 3);
    }
    let code = error
        .downcast_ref::<rusqlite::Error>()
        .and_then(rusqlite::Error::sqlite_error_code);
    if matches!(
        code,
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    ) {
        return otlp_error("503 Service Unavailable", 14);
    }
    otlp_error("500 Internal Server Error", 13)
}

fn response(
    status: &'static str,
    content_type: &'static str,
    body: impl Into<String>,
) -> DispatchResponse {
    DispatchResponse {
        status,
        content_type,
        body: body.into(),
        raw_body: None,
        shutdown: false,
        events: None,
    }
}

pub(crate) fn reject_request_headers(
    request: &HttpRequest,
    bind_address: SocketAddr,
    otlp_enabled: bool,
) -> Option<DispatchResponse> {
    let (path, _) = split_path_query(&request.path);
    let forbidden = || {
        if otlp_enabled && request.method == "POST" && request.path == config::OTLP_TRACES_PATH {
            otlp_error("403 Forbidden", 7)
        } else {
            response("403 Forbidden", "text/plain; charset=utf-8", "forbidden\n")
        }
    };
    if request
        .header("host")
        .is_some_and(|host| !host_allowed(host, bind_address))
    {
        eprintln!("security rejection: invalid host");
        return Some(forbidden());
    }
    if request
        .header("origin")
        .is_some_and(|origin| !origin_allowed(origin, bind_address))
    {
        eprintln!("security rejection: invalid origin");
        return Some(forbidden());
    }
    if matches!(
        request.header("sec-fetch-site"),
        Some("cross-site" | "same-site")
    ) {
        eprintln!("security rejection: cross-site request");
        return Some(forbidden());
    }
    if request.method == "POST" && request.path == config::OTLP_TRACES_PATH && !otlp_enabled {
        return Some(response(
            "404 Not Found",
            "text/plain; charset=utf-8",
            "not found\n",
        ));
    }
    if request.method == "POST" && request.path == config::OTLP_TRACES_PATH {
        let content_type = request.header("content-type");
        if !content_type.is_some_and(|value| value.eq_ignore_ascii_case(config::OTLP_CONTENT_TYPE))
        {
            return Some(otlp_error("415 Unsupported Media Type", 12));
        }
        let encoding = request.header("content-encoding").unwrap_or("identity");
        if !encoding.eq_ignore_ascii_case("identity") && !encoding.eq_ignore_ascii_case("gzip") {
            return Some(otlp_error("415 Unsupported Media Type", 12));
        }
    }
    if request.method == "POST" && path == "/api/snapshots" {
        let content_type = request.header("content-type").map(str::to_ascii_lowercase);
        if !matches!(
            content_type.as_deref(),
            Some("application/json" | "application/json; charset=utf-8")
        ) {
            eprintln!("ingest rejected: unsupported media type");
            return Some(response(
                "415 Unsupported Media Type",
                "text/plain; charset=utf-8",
                "unsupported media type\n",
            ));
        }
    }
    None
}

pub(crate) fn dispatch_request(
    request: HttpRequest,
    db_path: &Path,
    otlp_enabled: bool,
) -> DispatchResponse {
    let (path, _) = split_path_query(&request.path);
    if request.method == "POST" && request.path == config::OTLP_TRACES_PATH {
        if !otlp_enabled {
            return response("404 Not Found", "text/plain; charset=utf-8", "not found\n");
        }
        return dispatch_otlp(request, db_path);
    }
    if request.method == "POST" && path == "/api/shutdown" {
        let mut result = response("200 OK", "text/plain; charset=utf-8", "shutting down\n");
        result.shutdown = true;
        return result;
    }
    if request.method == "GET" && path == "/api/events" {
        let Some(subscription) = events::subscribe() else {
            return response(
                "503 Service Unavailable",
                "text/plain; charset=utf-8",
                "live updates unavailable\n",
            );
        };
        let mut result = response("200 OK", "text/event-stream", String::new());
        result.events = Some(subscription);
        return result;
    }
    let snapshot = if request.method == "POST" && path == "/api/snapshots" {
        let snapshot = match serde_json::from_slice::<Snapshot>(&request.body) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                eprintln!("ingest rejected: invalid snapshot");
                return response(
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    format!("bad request: {}\n", parse_reason(&error)),
                );
            }
        };
        if let Err(error) = validate_snapshot(&snapshot) {
            eprintln!("ingest rejected: invalid snapshot");
            return response(
                "400 Bad Request",
                "text/plain; charset=utf-8",
                format!("bad request: {}\n", reason(&error.to_string())),
            );
        }
        Some(snapshot)
    } else {
        None
    };
    match route(&request, db_path, snapshot.as_ref()) {
        Ok((status, content_type, body)) => response(status, content_type, body),
        Err(error) if error.downcast_ref::<ConflictError>().is_some() => response(
            "409 Conflict",
            "text/plain; charset=utf-8",
            format!("conflict: {}\n", reason(&error.to_string())),
        ),
        Err(error) => {
            eprintln!("request failed: {error:#}");
            response(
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
    use super::{dispatch_request, host_allowed, origin_allowed, url_decode};
    use crate::http::request::HttpRequest;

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
    fn otlp_endpoint_opt_in_returns_protobuf_status_and_empty_success() {
        let path = crate::testing::temp_db();
        let request = HttpRequest {
            method: "POST".into(),
            path: "/v1/traces".into(),
            headers: vec![("content-type".into(), "application/x-protobuf".into())],
            body: vec![],
        };
        let disabled = dispatch_request(request, &path, false);
        assert_eq!(disabled.status, "404 Not Found");
        let enabled = dispatch_request(
            HttpRequest {
                method: "POST".into(),
                path: "/v1/traces".into(),
                headers: vec![("content-type".into(), "application/x-protobuf".into())],
                body: vec![],
            },
            &path,
            true,
        );
        assert_eq!(enabled.status, "200 OK");
        assert_eq!(enabled.content_type, "application/x-protobuf");
        assert_eq!(enabled.raw_body.unwrap(), Vec::<u8>::new());
        let _ = std::fs::remove_file(path);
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

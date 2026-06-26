use std::path::Path;

use anyhow::Result;

use crate::{
    domain::{validate_snapshot, Snapshot},
    render,
    storage::SqliteStore,
};

use super::{
    request::{read_request, HttpRequest, RequestError},
    response::write_response,
    security::validate_request,
};

pub fn handle_connection(mut stream: std::net::TcpStream, db_path: &Path) -> Result<()> {
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(RequestError::PayloadTooLarge) => {
            return write_response(
                &mut stream,
                "413 Payload Too Large",
                "text/plain; charset=utf-8",
                "payload too large\n",
            );
        }
        Err(RequestError::BadRequest) => {
            return write_response(
                &mut stream,
                "400 Bad Request",
                "text/plain; charset=utf-8",
                "bad request\n",
            );
        }
    };

    if validate_request(&request).is_err() {
        if request.method == "POST"
            && request.path == "/api/snapshots"
            && !valid_content_type(&request)
        {
            return write_response(
                &mut stream,
                "415 Unsupported Media Type",
                "text/plain; charset=utf-8",
                "unsupported media type\n",
            );
        }
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            "forbidden\n",
        );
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
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => {
            let store = SqliteStore::open(db_path)?;
            Ok((
                "200 OK",
                "text/html; charset=utf-8",
                render::render_index_page(&store.list_traces()?),
            ))
        }
        ("POST", "/api/snapshots") => {
            import_snapshot_body_at(&request.body, db_path)?;
            Ok(("200 OK", "text/plain; charset=utf-8", "ok\n".into()))
        }
        _ if request.method == "GET" && request.path.starts_with("/traces/") => {
            let store = SqliteStore::open(db_path)?;
            match store.load_trace(&request.path[8..])? {
                Some(trace) => Ok((
                    "200 OK",
                    "text/html; charset=utf-8",
                    render::render_trace_page(&trace)?,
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

fn valid_content_type(request: &HttpRequest) -> bool {
    let Some(content_type) = request.header("content-type") else {
        return false;
    };
    let content_type = content_type.to_ascii_lowercase();
    content_type == "application/json" || content_type == "application/json; charset=utf-8"
}

pub fn import_snapshot_body_at(body: &[u8], db_path: &Path) -> Result<()> {
    let snapshot: Snapshot = serde_json::from_slice(body)?;
    validate_snapshot(&snapshot)?;
    let mut store = SqliteStore::open_or_create(db_path)?;
    store.import_snapshot(&snapshot)
}

use std::io::{BufRead, BufReader, Read};
use std::net::TcpStream;

use anyhow::{bail, Context, Result};

use crate::config::{HTTP_TIMEOUT, MAX_BODY_BYTES, MAX_HEADER_BYTES, MAX_PATH_LEN};

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub enum RequestError {
    BadRequest,
    PayloadTooLarge,
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest => formatter.write_str("bad request"),
            Self::PayloadTooLarge => formatter.write_str("payload too large"),
        }
    }
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub fn read_request(stream: &mut TcpStream) -> std::result::Result<HttpRequest, RequestError> {
    read_request_inner(stream).map_err(|err| match err.downcast_ref::<RequestErrorMarker>() {
        Some(RequestErrorMarker::PayloadTooLarge) => RequestError::PayloadTooLarge,
        _ => RequestError::BadRequest,
    })
}

fn read_request_inner(stream: &mut TcpStream) -> Result<HttpRequest> {
    stream.set_read_timeout(Some(HTTP_TIMEOUT))?;
    stream.set_write_timeout(Some(HTTP_TIMEOUT))?;

    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    if first.len() > MAX_HEADER_BYTES {
        bail!(RequestErrorMarker::BadRequest);
    }
    let mut parts = first.split_whitespace();
    let method = parts
        .next()
        .context(RequestErrorMarker::BadRequest)?
        .to_string();
    let path = parts
        .next()
        .context(RequestErrorMarker::BadRequest)?
        .to_string();
    let version = parts.next().context(RequestErrorMarker::BadRequest)?;
    if parts.next().is_some()
        || version != "HTTP/1.1"
        || path.len() > MAX_PATH_LEN
        || !method.bytes().all(|byte| byte.is_ascii_uppercase())
    {
        bail!(RequestErrorMarker::BadRequest);
    }

    let mut header_bytes = first.len();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            bail!(RequestErrorMarker::BadRequest);
        }
        header_bytes += read;
        if header_bytes > MAX_HEADER_BYTES {
            bail!(RequestErrorMarker::BadRequest);
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            bail!(RequestErrorMarker::BadRequest);
        };
        let name = name.trim();
        if name.is_empty() {
            bail!(RequestErrorMarker::BadRequest);
        }
        headers.push((name.to_string(), value.trim().to_string()));
    }

    if headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("transfer-encoding"))
    {
        bail!(RequestErrorMarker::BadRequest);
    }

    let content_lengths = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.parse::<usize>())
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if content_lengths.len() > 1 {
        bail!(RequestErrorMarker::BadRequest);
    }
    if method == "POST" && content_lengths.is_empty() {
        bail!(RequestErrorMarker::BadRequest);
    }
    let content_length = content_lengths.first().copied().unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        bail!(RequestErrorMarker::PayloadTooLarge);
    }
    let mut body = vec![0; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

#[derive(Debug)]
enum RequestErrorMarker {
    BadRequest,
    PayloadTooLarge,
}

impl std::fmt::Display for RequestErrorMarker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest => formatter.write_str("bad request"),
            Self::PayloadTooLarge => formatter.write_str("payload too large"),
        }
    }
}

impl std::error::Error for RequestErrorMarker {}

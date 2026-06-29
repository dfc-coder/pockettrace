use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::net::TcpStream;

use crate::config::{HTTP_TIMEOUT, MAX_BODY_BYTES, MAX_HEADER_BYTES, MAX_PATH_LEN};

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum RequestError {
    Bad(&'static str),
    Closed,
    PayloadTooLarge,
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bad(reason) => formatter.write_str(reason),
            Self::Closed => formatter.write_str("connection closed"),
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

pub fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, RequestError> {
    stream.set_read_timeout(Some(HTTP_TIMEOUT))?;
    stream.set_write_timeout(Some(HTTP_TIMEOUT))?;

    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    match reader.read_line(&mut first) {
        Ok(0) => return Err(RequestError::Closed),
        Ok(_) => {}
        Err(err) if is_interrupted_client_read(&err) => return Err(RequestError::Closed),
        Err(_) => return Err(RequestError::Bad("header read interrupted")),
    }
    if first.len() > MAX_HEADER_BYTES {
        return Err(RequestError::Bad("request line too large"));
    }
    if !first.ends_with('\n') {
        return Err(RequestError::Closed);
    }

    let mut parts = first.split_whitespace();
    let method = parts
        .next()
        .ok_or(RequestError::Bad("missing method"))?
        .to_string();
    let path = parts
        .next()
        .ok_or(RequestError::Bad("missing path"))?
        .to_string();
    let version = parts
        .next()
        .ok_or(RequestError::Bad("missing http version"))?;
    if parts.next().is_some() {
        return Err(RequestError::Bad("extra request-line parts"));
    }
    if version != "HTTP/1.1" {
        return Err(RequestError::Bad("unsupported http version"));
    }
    if path.len() > MAX_PATH_LEN {
        return Err(RequestError::Bad("path too long"));
    }
    if !method.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(RequestError::Bad("invalid method"));
    }

    let mut header_bytes = first.len();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let read = match reader.read_line(&mut line) {
            Ok(read) => read,
            Err(err) if is_interrupted_client_read(&err) => return Err(RequestError::Closed),
            Err(_) => return Err(RequestError::Bad("header read interrupted")),
        };
        if read == 0 {
            return Err(RequestError::Closed);
        }
        header_bytes += read;
        if header_bytes > MAX_HEADER_BYTES {
            return Err(RequestError::Bad("headers too large"));
        }
        if !line.ends_with('\n') {
            return Err(RequestError::Closed);
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(RequestError::Bad("malformed header"));
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(RequestError::Bad("empty header name"));
        }
        headers.push((name.to_string(), value.trim().to_string()));
    }

    if headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("transfer-encoding"))
    {
        return Err(RequestError::Bad("transfer-encoding unsupported"));
    }

    let content_lengths = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| {
            value
                .parse::<usize>()
                .map_err(|_| RequestError::Bad("invalid content-length"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if content_lengths.len() > 1 {
        return Err(RequestError::Bad("duplicate content-length"));
    }
    if method == "POST" && content_lengths.is_empty() {
        return Err(RequestError::Bad("missing content-length"));
    }
    let content_length = content_lengths.first().copied().unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err(RequestError::PayloadTooLarge);
    }
    let mut body = vec![0; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).map_err(|err| {
            if is_interrupted_client_read(&err) {
                RequestError::Closed
            } else {
                RequestError::Bad("incomplete body")
            }
        })?;
    }
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn is_interrupted_client_read(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::BrokenPipe
            | ErrorKind::ConnectionAborted
            | ErrorKind::ConnectionReset
            | ErrorKind::TimedOut
            | ErrorKind::WouldBlock
    )
}

impl From<std::io::Error> for RequestError {
    fn from(err: std::io::Error) -> Self {
        if is_interrupted_client_read(&err) {
            Self::Closed
        } else {
            Self::Bad("header read interrupted")
        }
    }
}

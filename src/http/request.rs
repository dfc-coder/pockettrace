use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::net::TcpStream;
use std::time::Instant;

use crate::config::{
    HTTP_REQUEST_TIMEOUT, HTTP_TIMEOUT, MAX_BODY_BYTES, MAX_HEADER_BYTES, MAX_PATH_LEN,
};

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
    // Reads use blocking sockets with timeouts.
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(HTTP_TIMEOUT))?;

    let deadline = Instant::now() + HTTP_REQUEST_TIMEOUT;
    let mut reader = BufReader::new(stream);
    let first = read_http_line(
        &mut reader,
        MAX_HEADER_BYTES,
        "request line too large",
        deadline,
    )?;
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
        let remaining = MAX_HEADER_BYTES.saturating_sub(header_bytes);
        let line = read_http_line(&mut reader, remaining, "headers too large", deadline)?;
        header_bytes += line.len();
        if line == "\r\n" || line == "\n" {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(RequestError::Bad("malformed header"));
        };
        if name.is_empty() {
            return Err(RequestError::Bad("empty header name"));
        }
        if !name.bytes().all(is_token) {
            return Err(RequestError::Bad("invalid header name"));
        }
        headers.push((name.to_string(), value.trim().to_string()));
    }

    let host_count = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("host"))
        .count();
    if host_count != 1 {
        return Err(RequestError::Bad("invalid host header count"));
    }
    for single in ["origin", "sec-fetch-site"] {
        let count = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(single))
            .count();
        if count > 1 {
            return Err(RequestError::Bad("duplicate header"));
        }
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
            if !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(RequestError::Bad("invalid content-length"));
            }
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
    read_body_until(&mut reader, &mut body, deadline)?;
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn is_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

fn read_http_line(
    reader: &mut BufReader<&mut TcpStream>,
    max_bytes: usize,
    too_large: &'static str,
    deadline: Instant,
) -> Result<String, RequestError> {
    let mut line = Vec::new();
    loop {
        set_read_timeout(reader.get_mut(), deadline)?;
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Err(RequestError::Closed);
        }
        let length = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        if line.len().saturating_add(length) > max_bytes {
            return Err(RequestError::Bad(too_large));
        }
        let complete = available[length - 1] == b'\n';
        line.extend_from_slice(&available[..length]);
        reader.consume(length);
        if complete {
            return String::from_utf8(line)
                .map_err(|_| RequestError::Bad("request contains invalid UTF-8"));
        }
    }
}

fn read_body_until(
    reader: &mut BufReader<&mut TcpStream>,
    mut body: &mut [u8],
    deadline: Instant,
) -> Result<(), RequestError> {
    while !body.is_empty() {
        set_read_timeout(reader.get_mut(), deadline)?;
        let read = reader.read(body)?;
        if read == 0 {
            return Err(RequestError::Bad("incomplete body"));
        }
        body = &mut body[read..];
    }
    Ok(())
}

fn set_read_timeout(stream: &TcpStream, deadline: Instant) -> Result<(), RequestError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(RequestError::Bad("request timed out"));
    }
    stream.set_read_timeout(Some(remaining.min(HTTP_TIMEOUT)))?;
    Ok(())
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

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        net::{TcpListener, TcpStream},
        thread,
        time::{Duration, Instant},
    };

    use super::{RequestError, read_request, set_read_timeout};

    #[test]
    fn request_reader_uses_blocking_mode_for_an_accepted_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        server.set_nonblocking(true).unwrap();
        let handler = thread::spawn(move || read_request(&mut server));
        thread::sleep(Duration::from_millis(50));
        let sent = client.write_all(b"GET /health HTTP/1.1\r\nHost: localhost:4319\r\n\r\n");
        assert_eq!(handler.join().unwrap().unwrap().path, "/health");
        sent.unwrap();
    }

    #[test]
    fn expired_request_deadline_stops_before_reading() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        assert!(matches!(
            set_read_timeout(&server, Instant::now()),
            Err(RequestError::Bad("request timed out"))
        ));
        drop(client);
    }
}

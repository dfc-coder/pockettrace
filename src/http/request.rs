use std::io;

use hyper::{
    body::{Body as _, Incoming},
    http::request::Parts,
};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt},
    time::{Instant, timeout_at},
};

use crate::config::{
    HTTP_REQUEST_TIMEOUT, HTTP_TIMEOUT, MAX_BODY_BYTES, MAX_HEADER_BYTES, MAX_HEADERS,
    MAX_PATH_LEN, OTLP_TRACES_PATH,
};

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Debug)]
pub(super) struct OtlpHeaderError;

impl std::fmt::Display for OtlpHeaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid OTLP request headers")
    }
}

impl std::error::Error for OtlpHeaderError {}

pub async fn preflight<R: AsyncBufRead + Unpin>(
    read: &mut R,
    accepted: Instant,
    otlp_enabled: bool,
) -> io::Result<Vec<u8>> {
    let deadline = accepted + HTTP_REQUEST_TIMEOUT;
    let mut head = Vec::new();
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let available = timeout_at(deadline.min(now + HTTP_TIMEOUT), read.fill_buf())
            .await
            .map_err(|_| io::ErrorKind::TimedOut)??;
        if available.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let count = available
            .iter()
            .position(|&b| b == b'\n')
            .map_or(available.len(), |i| i + 1);
        if head.len().saturating_add(count) > MAX_HEADER_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        head.extend_from_slice(&available[..count]);
        read.consume(count);
        if head.ends_with(b"\n\n") || head.ends_with(b"\n\r\n") {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut request = httparse::Request::new(&mut headers);
    if request.parse(&head) != Ok(httparse::Status::Complete(head.len()))
        || request.version != Some(1)
        || request
            .method
            .is_none_or(|method| !method.bytes().all(|byte| byte.is_ascii_uppercase()))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if request.path.is_some_and(|path| path.len() > MAX_PATH_LEN) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let otlp_route =
        otlp_enabled && request.method == Some("POST") && request.path == Some(OTLP_TRACES_PATH);
    let framing_error = |kind| {
        if otlp_route {
            io::Error::new(kind, OtlpHeaderError)
        } else {
            io::Error::from(kind)
        }
    };
    let mut host = 0;
    let mut origin = 0;
    let mut fetch_site = 0;
    let mut content_type = 0;
    let mut content_encoding = 0;
    let mut length = None;
    let mut transfer_encoding = None;
    for header in request.headers {
        match header.name.to_ascii_lowercase().as_str() {
            "host" => host += 1,
            "origin" => origin += 1,
            "sec-fetch-site" => fetch_site += 1,
            "content-type" => content_type += 1,
            "content-encoding" => content_encoding += 1,
            "content-length" => {
                if length.is_some() || !header.value.iter().all(u8::is_ascii_digit) {
                    return Err(framing_error(io::ErrorKind::InvalidData));
                }
                length = Some(
                    std::str::from_utf8(header.value)
                        .ok()
                        .and_then(|value| value.parse::<usize>().ok())
                        .ok_or_else(|| framing_error(io::ErrorKind::InvalidData))?,
                );
            }
            "transfer-encoding" => {
                if transfer_encoding.is_some()
                    || !otlp_route
                    || !header.value.eq_ignore_ascii_case(b"chunked")
                    || length.is_some()
                {
                    return Err(framing_error(io::ErrorKind::InvalidData));
                }
                transfer_encoding = Some(());
            }
            _ => {}
        }
    }
    if (request.method == Some("POST") && length.is_none() && transfer_encoding.is_none())
        || (length.is_some() && transfer_encoding.is_some())
    {
        return Err(framing_error(io::ErrorKind::InvalidData));
    }
    if host != 1 || origin > 1 || fetch_site > 1 || content_type > 1 || content_encoding > 1 {
        return Err(framing_error(io::ErrorKind::InvalidData));
    }
    if length.is_some_and(|length| length > MAX_BODY_BYTES) {
        return Err(framing_error(io::ErrorKind::FileTooLarge));
    }
    Ok(head)
}

pub fn from_hyper(parts: Parts) -> Result<HttpRequest, &'static str> {
    let path = parts.uri.to_string();
    let mut headers = Vec::with_capacity(parts.headers.len());
    for (name, value) in &parts.headers {
        let value = value.to_str().map_err(|_| "invalid header value")?;
        headers.push((name.as_str().to_owned(), value.to_owned()));
    }
    Ok(HttpRequest {
        method: parts.method.as_str().to_owned(),
        path,
        headers,
        body: Vec::new(),
    })
}

pub async fn read_body(mut incoming: Incoming, deadline: Instant) -> Result<Vec<u8>, &'static str> {
    if incoming
        .size_hint()
        .upper()
        .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err("payload too large");
    }
    let mut body = Vec::new();
    loop {
        let frame_deadline = deadline.min(Instant::now() + HTTP_TIMEOUT);
        let frame = tokio::time::timeout_at(
            frame_deadline,
            http_body_util::BodyExt::frame(&mut incoming),
        )
        .await
        .map_err(|_| "request timed out")?;
        let Some(frame) = frame else { break };
        let frame = frame.map_err(|_| "incomplete body")?;
        if let Ok(data) = frame.into_data() {
            if body.len().saturating_add(data.len()) > MAX_BODY_BYTES {
                return Err("payload too large");
            }
            body.extend_from_slice(&data);
        }
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::preflight;
    use tokio::io::BufReader;

    #[tokio::test]
    async fn hyper_reads_body_from_the_prefetched_stream() {
        use std::convert::Infallible;

        use http_body_util::{BodyExt, Full};
        use hyper::{Response, body::Incoming, server::conn::http1, service::service_fn};
        use hyper_util::rt::{TokioIo, TokioTimer};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (mut client, server) = tokio::io::duplex(4096);
        client
            .write_all(
                b"POST /sample HTTP/1.1\r\nHost: localhost\r\nContent-Length: 5\r\n\r\nabcde",
            )
            .await
            .unwrap();
        let connection = tokio::spawn(async move {
            let (read, write) = tokio::io::split(server);
            let mut read = tokio::io::BufReader::new(read);
            let head = preflight(&mut read, tokio::time::Instant::now(), false)
                .await
                .unwrap();
            let io = TokioIo::new(tokio::io::join(
                std::io::Cursor::new(head).chain(read),
                write,
            ));
            http1::Builder::new()
                .timer(TokioTimer::new())
                .keep_alive(false)
                .half_close(true)
                .serve_connection(
                    io,
                    service_fn(|request: hyper::Request<Incoming>| async move {
                        let body = request.into_body().collect().await.unwrap().to_bytes();
                        Ok::<_, Infallible>(Response::new(Full::new(body)))
                    }),
                )
                .await
                .unwrap();
        });
        let mut response = Vec::new();
        client.read_to_end(&mut response).await.unwrap();
        connection.await.unwrap();
        assert!(response.starts_with(b"HTTP/1.1 200 OK"));
        assert!(response.ends_with(b"\r\n\r\nabcde"));
    }

    #[tokio::test]
    async fn permits_chunked_only_on_enabled_exact_otlp_route() {
        let allowed =
            b"POST /v1/traces HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert!(
            preflight(
                &mut BufReader::new(&allowed[..]),
                tokio::time::Instant::now(),
                true
            )
            .await
            .is_ok()
        );
        let denied = b"POST /api/snapshots HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert!(
            preflight(
                &mut BufReader::new(&denied[..]),
                tokio::time::Instant::now(),
                true
            )
            .await
            .is_err()
        );
        let queried =
            b"POST /v1/traces?x HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert!(
            preflight(
                &mut BufReader::new(&queried[..]),
                tokio::time::Instant::now(),
                true
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn rejects_unsupported_transfer_encoding_at_the_header_boundary() {
        let raw = b"POST /api/snapshots HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n";
        let mut reader = BufReader::new(&raw[..]);
        assert_eq!(
            preflight(&mut reader, tokio::time::Instant::now(), false)
                .await
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidData
        );
    }

    #[tokio::test]
    async fn rejects_duplicate_content_length_before_hyper_normalizes_headers() {
        let raw = b"POST /sample HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n";
        let mut reader = BufReader::new(&raw[..]);
        assert_eq!(
            preflight(&mut reader, tokio::time::Instant::now(), false)
                .await
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidData
        );
    }
}

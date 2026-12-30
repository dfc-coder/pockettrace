use std::{
    future::Future,
    io,
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use anyhow::Result;
use bytes::Bytes;
use http_body_util::{BodyExt, Full, StreamBody, combinators::BoxBody};
use hyper::{
    Request, Response,
    body::{Frame, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
    sync::Semaphore,
    time::{Instant, Sleep},
};

use super::{
    request,
    response::{self, CONTENT_SECURITY_POLICY},
    router::{self, DispatchResponse},
};

const ACTIVE: usize = 8;
const ADMITTED: usize = 64;
type ResponseBody = BoxBody<Bytes, std::convert::Infallible>;

#[allow(dead_code)]
pub fn run_server(
    listener: TcpListener,
    db_path: PathBuf,
    shutdown: Arc<AtomicBool>,
) -> Result<()> {
    run_server_with_otlp(listener, db_path, shutdown, false)
}

pub fn run_server_with_otlp(
    listener: TcpListener,
    db_path: PathBuf,
    shutdown: Arc<AtomicBool>,
    otlp_enabled: bool,
) -> Result<()> {
    let address = listener.local_addr()?;
    let otlp_enabled = otlp_enabled && address.ip().is_loopback();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let admitted = Arc::new(Semaphore::new(ACTIVE + ADMITTED));
        let active = Arc::new(Semaphore::new(ACTIVE));
        while !shutdown.load(Ordering::Relaxed) {
            let (stream, _) = tokio::select! {
                result = listener.accept() => result?,
                _ = tokio::time::sleep(Duration::from_millis(25)) => continue,
            };
            let accepted_at = Instant::now();
            let Ok(admission) = admitted.clone().try_acquire_owned() else {
                reject_busy(stream).await;
                continue;
            };
            let active = active.clone();
            let db_path = db_path.clone();
            let shutdown = shutdown.clone();
            tokio::spawn(async move {
                let _admission = admission;
                let Ok(_active) = active.acquire_owned().await else {
                    return;
                };
                if let Err(error) = serve_socket(
                    stream,
                    db_path,
                    address,
                    shutdown,
                    accepted_at,
                    otlp_enabled,
                )
                .await
                {
                    eprintln!("request failed: {error:#}");
                }
            });
        }
        Ok(())
    })
}

async fn reject_busy(mut stream: TcpStream) {
    let response = raw_response(
        "503 Service Unavailable",
        "text/plain; charset=utf-8",
        b"server busy\n",
    );
    let _ = tokio::time::timeout(crate::config::HTTP_TIMEOUT, stream.write_all(&response)).await;
    let _ = stream.shutdown().await;
}

async fn serve_socket(
    stream: TcpStream,
    db_path: PathBuf,
    address: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accepted: Instant,
    otlp_enabled: bool,
) -> Result<()> {
    let (read, write) = tokio::io::split(stream);
    let write = WriteTimeout::new(write, crate::config::HTTP_TIMEOUT);
    let mut read = BufReader::new(read);
    let head = match request::preflight(&mut read, accepted, otlp_enabled).await {
        Ok(head) => head,
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
        Err(error) => {
            let mut write = write;
            let _ = if error
                .get_ref()
                .is_some_and(|cause| cause.is::<request::OtlpHeaderError>())
            {
                let (status, code) = if error.kind() == std::io::ErrorKind::FileTooLarge {
                    ("413 Payload Too Large", 8)
                } else {
                    ("400 Bad Request", 3)
                };
                let body = crate::otlp::error_body(code);
                write
                    .write_all(&raw_response(
                        status,
                        crate::config::OTLP_CONTENT_TYPE,
                        &body,
                    ))
                    .await
            } else {
                let (status, body) = match error.kind() {
                    std::io::ErrorKind::InvalidData => ("400 Bad Request", "bad request\n"),
                    std::io::ErrorKind::FileTooLarge => {
                        ("413 Payload Too Large", "payload too large\n")
                    }
                    _ => ("408 Request Timeout", "request timed out\n"),
                };
                write
                    .write_all(&raw_response(
                        status,
                        "text/plain; charset=utf-8",
                        body.as_bytes(),
                    ))
                    .await
            };
            return Ok(());
        }
    };
    let io = TokioIo::new(tokio::io::join(
        std::io::Cursor::new(head).chain(read),
        write,
    ));
    let mut builder = http1::Builder::new();
    builder
        .keep_alive(false)
        .half_close(true)
        .title_case_headers(true)
        .auto_date_header(false)
        .max_header_size(crate::config::MAX_HEADER_BYTES)
        .max_headers(crate::config::MAX_HEADERS)
        .header_read_timeout(crate::config::HTTP_REQUEST_TIMEOUT)
        .timer(TokioTimer::new());
    let shutdown_after = Arc::new(AtomicBool::new(false));
    let request_shutdown = shutdown_after.clone();
    builder
        .serve_connection(
            io,
            service_fn(|request: Request<Incoming>| {
                let db_path = db_path.clone();
                let request_shutdown = request_shutdown.clone();
                async move {
                    let (parts, incoming) = request.into_parts();
                    let otlp = otlp_enabled
                        && parts.method == hyper::Method::POST
                        && parts
                            .uri
                            .path_and_query()
                            .is_some_and(|path| path.as_str() == crate::config::OTLP_TRACES_PATH);
                    let Ok(mut request) = request::from_hyper(parts) else {
                        let response = if otlp {
                            router::otlp_error("400 Bad Request", 3)
                        } else {
                            error_dispatch("400 Bad Request", "bad request\n")
                        };
                        return Ok::<_, std::convert::Infallible>(make_response(response));
                    };
                    if let Some(rejection) =
                        router::reject_request_headers(&request, address, otlp_enabled)
                    {
                        return Ok(make_response(rejection));
                    }
                    request.body = match request::read_body(
                        incoming,
                        accepted + crate::config::HTTP_REQUEST_TIMEOUT,
                    )
                    .await
                    {
                        Ok(body) => body,
                        Err("payload too large") => {
                            let response = if otlp {
                                router::otlp_error("413 Payload Too Large", 8)
                            } else {
                                error_dispatch("413 Payload Too Large", "payload too large\n")
                            };
                            return Ok::<_, std::convert::Infallible>(make_response(response));
                        }
                        Err("request timed out") => {
                            let response = if otlp {
                                router::otlp_error("408 Request Timeout", 4)
                            } else {
                                error_dispatch("408 Request Timeout", "request timed out\n")
                            };
                            return Ok(make_response(response));
                        }
                        Err(_) => {
                            let response = if otlp {
                                router::otlp_error("400 Bad Request", 3)
                            } else {
                                error_dispatch("400 Bad Request", "bad request\n")
                            };
                            return Ok(make_response(response));
                        }
                    };
                    let dispatch = tokio::task::spawn_blocking(move || {
                        router::dispatch_request(request, &db_path, otlp_enabled)
                    })
                    .await
                    .unwrap_or_else(|error| {
                        eprintln!("request dispatch failed: {error}");
                        error_dispatch("500 Internal Server Error", "internal server error\n")
                    });
                    if dispatch.shutdown {
                        request_shutdown.store(true, Ordering::Relaxed);
                    }
                    Ok(make_response(dispatch))
                }
            }),
        )
        .await?;
    if shutdown_after.load(Ordering::Relaxed) {
        shutdown.store(true, Ordering::Relaxed);
    }
    Ok(())
}

struct WriteTimeout<W> {
    inner: W,
    timeout: Duration,
    sleep: Pin<Box<Sleep>>,
    active: bool,
}

impl<W> WriteTimeout<W> {
    fn new(inner: W, timeout: Duration) -> Self {
        Self {
            inner,
            timeout,
            sleep: Box::pin(tokio::time::sleep(timeout)),
            active: false,
        }
    }

    fn begin(&mut self) {
        if !self.active {
            self.sleep.as_mut().reset(Instant::now() + self.timeout);
            self.active = true;
        }
    }

    fn timed_out(&mut self, context: &mut Context<'_>) -> bool {
        self.sleep.as_mut().poll(context).is_ready()
    }
}

impl<W: AsyncRead + Unpin> AsyncRead for WriteTimeout<W> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(context, buffer)
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for WriteTimeout<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.begin();
        match Pin::new(&mut self.inner).poll_write(context, buffer) {
            Poll::Pending if self.timed_out(context) => {
                Poll::Ready(Err(io::ErrorKind::TimedOut.into()))
            }
            Poll::Pending => Poll::Pending,
            result => {
                self.active = false;
                result
            }
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.begin();
        match Pin::new(&mut self.inner).poll_flush(context) {
            Poll::Pending if self.timed_out(context) => {
                Poll::Ready(Err(io::ErrorKind::TimedOut.into()))
            }
            Poll::Pending => Poll::Pending,
            result => {
                self.active = false;
                result
            }
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.begin();
        match Pin::new(&mut self.inner).poll_shutdown(context) {
            Poll::Pending if self.timed_out(context) => {
                Poll::Ready(Err(io::ErrorKind::TimedOut.into()))
            }
            Poll::Pending => Poll::Pending,
            result => {
                self.active = false;
                result
            }
        }
    }
}

fn error_dispatch(status: &'static str, body: &'static str) -> DispatchResponse {
    DispatchResponse {
        status,
        content_type: "text/plain; charset=utf-8",
        body: body.into(),
        raw_body: None,
        shutdown: false,
        events: None,
    }
}

fn raw_response(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Security-Policy: {CONTENT_SECURITY_POLICY}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ).into_bytes();
    response.extend_from_slice(body);
    response
}

fn make_response(dispatch: DispatchResponse) -> Response<ResponseBody> {
    let mut response = if let Some(subscription) = dispatch.events {
        let stream = futures_util::stream::unfold(subscription, |mut subscription| async move {
            let event = subscription.next_event().await?;
            Some((Ok(Frame::data(Bytes::from_static(event))), subscription))
        });
        Response::new(StreamBody::new(stream).boxed())
    } else {
        Response::new(
            Full::new(Bytes::from(
                dispatch
                    .raw_body
                    .unwrap_or_else(|| dispatch.body.into_bytes()),
            ))
            .boxed(),
        )
    };
    *response.status_mut() = dispatch
        .status
        .split_whitespace()
        .next()
        .and_then(|status| status.parse().ok())
        .unwrap_or(hyper::StatusCode::INTERNAL_SERVER_ERROR);
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, dispatch.content_type.parse().unwrap());
    response::add_hardening_headers(response.headers_mut());
    response.headers_mut().insert(
        header::CONNECTION,
        header::HeaderValue::from_static("close"),
    );
    response
}

#[cfg(test)]
mod tests {
    use std::time::Duration;
    use tokio::io::AsyncWriteExt;

    use super::WriteTimeout;

    #[tokio::test]
    async fn stalled_write_times_out() {
        let (writer, _reader) = tokio::io::duplex(1);
        let mut writer = WriteTimeout::new(writer, Duration::from_millis(20));
        let error = writer.write_all(b"blocked").await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    }
}

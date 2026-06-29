use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use anyhow::Result;

static LISTENERS: OnceLock<Mutex<Vec<mpsc::Sender<()>>>> = OnceLock::new();

pub fn subscribe() -> mpsc::Receiver<()> {
    let (sender, receiver) = mpsc::channel();
    listeners().lock().unwrap().push(sender);
    receiver
}

pub fn broadcast_trace_update() {
    if let Ok(mut listeners) = listeners().lock() {
        listeners.retain(|listener| listener.send(()).is_ok());
    }
}

pub fn write_event_stream(mut stream: TcpStream, receiver: mpsc::Receiver<()>) -> Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write_all(
        &mut stream,
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'self'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",
    )?;

    // ponytail: one worker per SSE client; switch to nonblocking I/O if local UI fan-out grows.
    loop {
        match receiver.recv_timeout(Duration::from_secs(15)) {
            Ok(()) => write_all(&mut stream, b"event: traces\ndata: updated\n\n")?,
            Err(mpsc::RecvTimeoutError::Timeout) => write_all(&mut stream, b": heartbeat\n\n")?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn listeners() -> &'static Mutex<Vec<mpsc::Sender<()>>> {
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn write_all(stream: &mut TcpStream, bytes: &[u8]) -> Result<()> {
    match stream.write_all(bytes) {
        Ok(()) => Ok(()),
        Err(err)
            if matches!(
                err.kind(),
                ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            ) =>
        {
            Ok(())
        }
        Err(err) => Err(err.into()),
    }
}

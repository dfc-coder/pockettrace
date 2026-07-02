use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::time::Duration;

use anyhow::Result;

static LISTENERS: OnceLock<Mutex<Vec<Listener>>> = OnceLock::new();
static NEXT_LISTENER_ID: AtomicU64 = AtomicU64::new(1);

struct Listener {
    id: u64,
    sender: mpsc::Sender<()>,
}

pub struct Subscription {
    id: u64,
    receiver: mpsc::Receiver<()>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        unsubscribe(self.id);
    }
}

pub fn subscribe() -> Subscription {
    let (sender, receiver) = mpsc::channel();
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut listeners) = listeners().lock() {
        listeners.push(Listener { id, sender });
    }
    Subscription { id, receiver }
}

pub fn broadcast_trace_update() {
    if let Ok(mut listeners) = listeners().lock() {
        listeners.retain(|listener| listener.sender.send(()).is_ok());
    }
}

pub fn write_event_stream(mut stream: TcpStream, subscription: Subscription) -> Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    if !write_all(
        &mut stream,
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'self'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",
    )? {
        return Ok(());
    }

    // ponytail: one worker per SSE client; switch to nonblocking I/O if local UI fan-out grows.
    loop {
        let alive = match subscription.receiver.recv_timeout(Duration::from_secs(5)) {
            Ok(()) => write_all(&mut stream, b"event: traces\ndata: updated\n\n")?,
            Err(mpsc::RecvTimeoutError::Timeout) => write_all(&mut stream, b": heartbeat\n\n")?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if !alive {
            return Ok(());
        }
    }
}

fn listeners() -> &'static Mutex<Vec<Listener>> {
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn unsubscribe(id: u64) {
    if let Ok(mut listeners) = listeners().lock() {
        listeners.retain(|listener| listener.id != id);
    }
}

fn write_all(stream: &mut TcpStream, bytes: &[u8]) -> Result<bool> {
    match stream.write_all(bytes) {
        Ok(()) => Ok(true),
        Err(err) if client_disconnected(&err) => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn client_disconnected(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
    )
}

#[cfg(test)]
mod tests {
    use super::client_disconnected;
    use std::io::{Error, ErrorKind};

    #[test]
    fn detects_client_disconnects() {
        for kind in [
            ErrorKind::BrokenPipe,
            ErrorKind::ConnectionReset,
            ErrorKind::ConnectionAborted,
        ] {
            assert!(client_disconnected(&Error::from(kind)));
        }
        assert!(!client_disconnected(&Error::from(ErrorKind::TimedOut)));
    }

    #[test]
    fn dropping_subscription_prunes_listener() {
        let subscription = super::subscribe();
        let id = subscription.id;
        drop(subscription);
        assert!(
            !super::listeners()
                .lock()
                .unwrap()
                .iter()
                .any(|listener| listener.id == id)
        );
    }
}

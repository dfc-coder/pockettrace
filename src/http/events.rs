use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::time::Duration;

use anyhow::Result;

use crate::config::MAX_SSE_CONNECTIONS;

static LISTENERS: OnceLock<Mutex<Vec<Listener>>> = OnceLock::new();
static NEXT_LISTENER_ID: AtomicU64 = AtomicU64::new(1);
struct Listener {
    id: u64,
    sender: mpsc::SyncSender<()>,
}

impl Listener {
    fn new(id: u64) -> (Self, mpsc::Receiver<()>) {
        let (sender, receiver) = mpsc::sync_channel(1);
        (Self { id, sender }, receiver)
    }

    fn notify(&self) -> bool {
        // A pending update already tells the client to fetch the latest state.
        !matches!(
            self.sender.try_send(()),
            Err(mpsc::TrySendError::Disconnected(()))
        )
    }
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

pub fn subscribe() -> Option<Subscription> {
    let mut listeners = listeners().lock().ok()?;
    if listeners.len() >= MAX_SSE_CONNECTIONS {
        return None;
    }
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    let (listener, receiver) = Listener::new(id);
    listeners.push(listener);
    Some(Subscription { id, receiver })
}

pub fn broadcast_trace_update() {
    if let Ok(mut listeners) = listeners().lock() {
        listeners.retain(Listener::notify);
    }
}

pub fn write_event_stream(mut stream: TcpStream, subscription: Subscription) -> Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    if !write_all(
        &mut stream,
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'\r\nConnection: close\r\n\r\n",
    )? {
        return Ok(());
    }

    // Live SSE uses one worker per connection; raise MAX_SSE_CONNECTIONS only with more workers.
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
    fn slow_subscriber_keeps_only_one_pending_update() {
        let (listener, receiver) = super::Listener::new(1);
        for _ in 0..10 {
            assert!(listener.notify());
        }
        assert_eq!(receiver.try_recv(), Ok(()));
        assert_eq!(receiver.try_recv(), Err(super::mpsc::TryRecvError::Empty));
        assert!(listener.notify());
        assert_eq!(receiver.try_recv(), Ok(()));
        drop(receiver);
        assert!(!listener.notify());
    }

    #[test]
    fn dropping_subscription_prunes_listener() {
        let subscription = super::subscribe().unwrap();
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

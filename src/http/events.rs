use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use tokio::{sync::mpsc, time::timeout};

use crate::config::MAX_SSE_CONNECTIONS;

static LISTENERS: OnceLock<Mutex<Vec<Listener>>> = OnceLock::new();
static NEXT_LISTENER_ID: AtomicU64 = AtomicU64::new(1);
struct Listener {
    id: u64,
    sender: mpsc::Sender<()>,
}

impl Listener {
    fn new(id: u64) -> (Self, mpsc::Receiver<()>) {
        let (sender, receiver) = mpsc::channel(1);
        (Self { id, sender }, receiver)
    }

    fn notify(&self) -> bool {
        // One pending update is enough: the client reloads the latest state.
        !matches!(
            self.sender.try_send(()),
            Err(mpsc::error::TrySendError::Closed(()))
        )
    }
}

pub struct Subscription {
    id: u64,
    receiver: mpsc::Receiver<()>,
}

impl Subscription {
    pub async fn next_event(&mut self) -> Option<&'static [u8]> {
        match timeout(Duration::from_secs(5), self.receiver.recv()).await {
            Ok(Some(())) => Some(b"event: traces\ndata: updated\n\n"),
            Ok(None) => None,
            Err(_) => Some(b": heartbeat\n\n"),
        }
    }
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

fn listeners() -> &'static Mutex<Vec<Listener>> {
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn unsubscribe(id: u64) {
    if let Ok(mut listeners) = listeners().lock() {
        listeners.retain(|listener| listener.id != id);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn slow_subscriber_keeps_only_one_pending_update() {
        let (listener, mut receiver) = super::Listener::new(1);
        for _ in 0..10 {
            assert!(listener.notify());
        }
        assert_eq!(receiver.try_recv(), Ok(()));
        assert_eq!(
            receiver.try_recv(),
            Err(super::mpsc::error::TryRecvError::Empty)
        );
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

use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

use anyhow::Result;

use super::{response::write_response, router::handle_connection};

const WORKERS: usize = 8;
const QUEUE_CAPACITY: usize = 64;

pub fn run_server(
    listener: TcpListener,
    db_path: PathBuf,
    shutdown: Arc<AtomicBool>,
) -> Result<()> {
    let bind_address = listener.local_addr()?;
    let (sender, receiver) = mpsc::sync_channel::<TcpStream>(QUEUE_CAPACITY);
    let receiver = Arc::new(Mutex::new(receiver));

    for _ in 0..WORKERS {
        let receiver = Arc::clone(&receiver);
        let db_path = db_path.clone();
        let shutdown = Arc::clone(&shutdown);
        std::thread::spawn(move || {
            while !shutdown.load(Ordering::Relaxed) {
                let stream = match receiver
                    .lock()
                    .ok()
                    .and_then(|rx| rx.recv_timeout(Duration::from_millis(100)).ok())
                {
                    Some(stream) => stream,
                    None => continue,
                };
                if let Err(err) = handle_connection(stream, &db_path, &shutdown, bind_address) {
                    eprintln!("request failed: {err:#}");
                }
            }
        });
    }

    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                if shutdown.load(Ordering::Relaxed) {
                    break;
                }
                match sender.try_send(stream) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(mut stream)) => {
                        let _ = write_response(
                            &mut stream,
                            "503 Service Unavailable",
                            "text/plain; charset=utf-8",
                            "server busy\n",
                        );
                        let _ = stream.shutdown(Shutdown::Both);
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                }
            }
            Err(err) => {
                eprintln!("accept failed: {err:#}");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    Ok(())
}

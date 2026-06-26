use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, mpsc};

use anyhow::Result;

use super::{response::write_response, router::handle_connection, server::ServerConfig};

pub fn run_worker_pool(listener: TcpListener, config: ServerConfig) -> Result<()> {
    let (sender, receiver) = mpsc::sync_channel::<TcpStream>(config.queue_capacity);
    let receiver = Arc::new(Mutex::new(receiver));
    for _ in 0..config.workers {
        let receiver = Arc::clone(&receiver);
        let db_path = config.db_path.clone();
        std::thread::spawn(move || {
            loop {
                let stream = match receiver.lock().ok().and_then(|rx| rx.recv().ok()) {
                    Some(stream) => stream,
                    None => break,
                };
                if let Err(err) = handle_connection(stream, &db_path) {
                    eprintln!("request failed: {err:#}");
                }
            }
        });
    }

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => match sender.try_send(stream) {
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
            },
            Err(err) => eprintln!("accept failed: {err:#}"),
        }
    }
    Ok(())
}

use std::net::TcpListener;
use std::path::PathBuf;

use anyhow::Result;

use crate::config::{db_path, QUEUE_CAPACITY, WORKER_COUNT};

use super::worker_pool::run_worker_pool;

#[derive(Clone)]
pub struct ServerConfig {
    pub db_path: PathBuf,
    pub workers: usize,
    pub queue_capacity: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            db_path: db_path().to_path_buf(),
            workers: WORKER_COUNT,
            queue_capacity: QUEUE_CAPACITY,
        }
    }
}

pub fn serve() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:4319")?;
    eprintln!("pockettrace listening on http://127.0.0.1:4319");
    serve_listener(listener, ServerConfig::default())
}

pub fn serve_listener(listener: TcpListener, config: ServerConfig) -> Result<()> {
    run_worker_pool(listener, config)
}

use std::net::TcpListener;
use std::sync::{atomic::AtomicBool, Arc};

use anyhow::Result;

use crate::config::db_path;

use super::worker_pool::run_server;

pub fn serve() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:4319")?;
    eprintln!("pockettrace listening on http://127.0.0.1:4319");
    run_server(
        listener,
        db_path().to_path_buf(),
        Arc::new(AtomicBool::new(false)),
    )
}

use std::net::TcpListener;
use std::path::Path;
use std::sync::{atomic::AtomicBool, Arc};

use anyhow::Result;

use crate::storage::SqliteStore;

use super::worker_pool::run_server;

pub fn serve(db_path: &Path) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:4319")?;
    eprintln!("pockettrace {}", env!("CARGO_PKG_VERSION"));
    eprintln!("local url: http://127.0.0.1:4319");
    eprintln!("db path: {}", db_path.display());
    eprintln!(
        "shutdown: curl -i -X POST http://127.0.0.1:4319/api/shutdown -H 'Host: 127.0.0.1:4319' -H 'Content-Length: 0'"
    );
    SqliteStore::open_or_create(db_path)?;
    run_server(
        listener,
        db_path.to_path_buf(),
        Arc::new(AtomicBool::new(false)),
    )
}

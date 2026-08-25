use std::env;
use std::net::{IpAddr, TcpListener};
use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

use anyhow::Result;

use crate::{config, storage::SqliteStore};

use super::worker_pool::run_server;

pub fn serve(db_path: &Path) -> Result<()> {
    let configured_bind = env::var("POCKETTRACE_BIND").ok();
    let bind_address = config::parse_bind_address(configured_bind.as_deref())?;
    let listener = TcpListener::bind(bind_address)?;

    eprintln!("pockettrace {}", env!("CARGO_PKG_VERSION"));
    eprintln!("bind address: {bind_address}");
    eprintln!("local url: http://127.0.0.1:4319");
    if !matches!(bind_address.ip(), IpAddr::V4(ip) if ip.is_loopback())
        && !matches!(bind_address.ip(), IpAddr::V6(ip) if ip.is_loopback())
    {
        eprintln!(
            "warning: PocketTrace is bound beyond loopback; use only on a trusted local development network"
        );
    }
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

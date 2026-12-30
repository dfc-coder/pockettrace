use std::env;
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

use anyhow::Result;

use crate::{config, storage::SqliteStore};

use super::worker_pool::run_server_with_otlp;

pub fn serve(db_path: &Path) -> Result<()> {
    let configured_bind = env::var("POCKETTRACE_BIND").ok();
    let bind_address = config::parse_bind_address(configured_bind.as_deref())?;
    let listener = TcpListener::bind(bind_address)?;
    let bind_address = listener.local_addr()?;

    eprintln!("pockettrace {}", env!("CARGO_PKG_VERSION"));
    eprintln!("bind address: {bind_address}");
    eprintln!("local url: http://{bind_address}");
    if !bind_address.ip().is_loopback() {
        eprintln!(
            "warning: PocketTrace is bound beyond loopback; use only on a trusted local development network"
        );
    }
    eprintln!("db path: {}", db_path.display());
    eprintln!(
        "shutdown: curl -i -X POST http://{bind_address}/api/shutdown -H 'Host: {bind_address}' -H 'Content-Length: 0'"
    );
    let otlp_setting = env::var("POCKETTRACE_OTLP").ok();
    let otlp_enabled = otlp_setting.as_deref() == Some("1");
    if otlp_enabled {
        eprintln!(
            "warning: local OTLP trace ingestion is enabled at http://{bind_address}{}; incoming trace names and retained attributes will be stored in the database",
            config::OTLP_TRACES_PATH
        );
    } else if otlp_setting.is_some() {
        eprintln!("warning: POCKETTRACE_OTLP is ignored unless it is exactly 1");
    }
    SqliteStore::open_or_create(db_path)?;
    run_server_with_otlp(
        listener,
        db_path.to_path_buf(),
        Arc::new(AtomicBool::new(false)),
        otlp_enabled,
    )
}

use std::{fs, path::Path};

use anyhow::{bail, Context, Result};

use crate::{
    config::db_path,
    domain::{validate_snapshot, Snapshot},
    http, render,
    storage::SqliteStore,
};

pub fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("import") => {
            let path = args
                .next()
                .context("usage: pockettrace import <snapshot.json>")?;
            let snapshot = read_snapshot(Path::new(&path))?;
            validate_snapshot(&snapshot)?;
            let mut store = SqliteStore::open_or_create(db_path())?;
            store.import_snapshot(&snapshot)?;
            println!(
                "imported {} trace(s), {} span(s)",
                snapshot.traces.len(),
                snapshot.spans.len()
            );
            Ok(())
        }
        Some("list") => {
            let store = SqliteStore::open(db_path())?;
            for trace in store.list_traces()? {
                println!(
                    "{}\t{}\t{}ms\t{}",
                    trace.id, trace.name, trace.duration_ms, trace.status
                );
            }
            Ok(())
        }
        Some("show") => {
            let trace_id = args.next().context("usage: pockettrace show <trace_id>")?;
            let store = SqliteStore::open(db_path())?;
            let Some(trace) = store.load_trace(&trace_id)? else {
                bail!("trace not found: {trace_id}");
            };
            print!("{}", render::render_trace(&trace)?);
            Ok(())
        }
        Some("serve") => http::serve(),
        _ => bail!("usage: pockettrace <import|list|show|serve>"),
    }
}

fn read_snapshot(path: &Path) -> Result<Snapshot> {
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))
}

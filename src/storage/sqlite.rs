use std::{fs, path::Path};

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};

use super::schema::{configure_db, init_db};

pub struct SqliteStore {
    pub(super) db: Connection,
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .with_context(|| format!("open database {}", path.display()))?;
        configure_db(&db)?;
        Ok(Self { db })
    }

    pub fn open_or_create(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let db =
            Connection::open(path).with_context(|| format!("open database {}", path.display()))?;
        configure_db(&db)?;
        init_db(&db)?;
        Ok(Self { db })
    }

    pub fn journal_mode(&self) -> Result<String> {
        Ok(self
            .db
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?)
    }

    pub fn busy_timeout(&self) -> Result<u64> {
        Ok(self
            .db
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))?)
    }
}

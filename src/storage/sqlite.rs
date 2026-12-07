use std::{fs, path::Path};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};

use super::schema::{configure_db, init_db};

pub struct SqliteStore {
    pub(super) db: Connection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeleteOutcome {
    pub traces: u64,
    pub spans: u64,
    pub wal_truncated: bool,
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<Self> {
        Self::connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
    }

    pub fn delete_trace(&mut self, id: &str) -> Result<Option<DeleteOutcome>> {
        self.db.pragma_update(None, "secure_delete", true)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM traces WHERE id = ?1)",
            [id],
            |row| row.get(0),
        )?;
        if !exists {
            tx.rollback()?;
            return Ok(None);
        }
        let spans = tx.execute("DELETE FROM spans WHERE trace_id = ?1", params![id])? as u64;
        let traces = tx.execute("DELETE FROM traces WHERE id = ?1", params![id])? as u64;
        tx.commit()?;
        Ok(Some(DeleteOutcome {
            traces,
            spans,
            wal_truncated: self.checkpoint_wal(),
        }))
    }

    pub fn delete_all(&mut self) -> Result<DeleteOutcome> {
        self.db.pragma_update(None, "secure_delete", true)?;
        let tx = self.db.transaction()?;
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        let spans = tx.execute("DELETE FROM spans", [])? as u64;
        let traces = tx.execute("DELETE FROM traces", [])? as u64;
        tx.commit()?;
        Ok(DeleteOutcome {
            traces,
            spans,
            wal_truncated: self.checkpoint_wal(),
        })
    }

    fn checkpoint_wal(&self) -> bool {
        self.db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                let busy: i64 = row.get(0)?;
                Ok(busy == 0)
            })
            .unwrap_or(false)
    }

    pub fn open_or_create(path: &Path) -> Result<Self> {
        if path == crate::config::db_path() {
            prepare_default_database(path)?;
        } else {
            if let Some(parent) = path.parent() {
                create_private_directories(parent)?;
            }
            create_private_file(path)?;
        }
        Self::connect(path, OpenFlags::default())
    }

    fn connect(path: &Path, mut flags: OpenFlags) -> Result<Self> {
        if path == crate::config::db_path() {
            check_default_path(path)?;
            flags.remove(OpenFlags::SQLITE_OPEN_CREATE);
            flags.insert(OpenFlags::SQLITE_OPEN_NOFOLLOW);
        }
        let db = Connection::open_with_flags(path, flags)
            .with_context(|| format!("open database {}", path.display()))?;
        configure_db(&db)?;
        init_db(&db)?;
        Ok(Self { db })
    }
}

fn prepare_default_database(path: &Path) -> Result<()> {
    let parent = path.parent().expect("default database has parent");
    if !parent.exists() {
        #[cfg(unix)]
        let created = fs::DirBuilder::new().mode(0o700).create(parent);
        #[cfg(not(unix))]
        let created = fs::create_dir(parent);
        already_exists_ok(created)?;
    }
    check_default_directory(parent)?;
    if !path.exists() {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        already_exists_ok(options.open(path).map(drop))?;
    }
    check_default_file(path)
}

fn already_exists_ok(result: std::io::Result<()>) -> std::io::Result<()> {
    result.or_else(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            Ok(())
        } else {
            Err(error)
        }
    })
}

fn check_default_path(path: &Path) -> Result<()> {
    check_default_directory(path.parent().expect("default database has parent"))?;
    check_default_file(path)
}

fn check_default_directory(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() {
        bail!("default database directory is not a real directory");
    }
    check_default_writable(&metadata)
}

fn check_default_file(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        bail!("default database path is not a regular file");
    }
    check_default_writable(&metadata)
}

fn check_default_writable(metadata: &fs::Metadata) -> Result<()> {
    #[cfg(unix)]
    if metadata.permissions().mode() & 0o077 != 0 {
        bail!("default database path is accessible by group or others; see README.md persistence");
    }
    let _ = metadata;
    Ok(())
}

fn create_private_directories(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(path)
    }
}

fn create_private_file(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    match options.open(path) {
        Ok(file) => drop(file),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::{SqliteStore, prepare_default_database};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn fresh_default_database_has_private_modes_and_wal_files() {
        let root = std::env::temp_dir().join(format!("pockettrace-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join(".pockettrace/pockettrace.db");
        prepare_default_database(&path).unwrap();
        assert_eq!(
            std::fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let store = SqliteStore::open_or_create(&path).unwrap();
        store
            .db
            .execute_batch("CREATE TABLE mode_test (id INTEGER);")
            .unwrap();
        let wal = path.with_file_name("pockettrace.db-wal");
        let shm = path.with_file_name("pockettrace.db-shm");
        assert!(wal.exists());
        assert!(shm.exists());
        assert_eq!(
            std::fs::metadata(wal).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(shm).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explicit_database_paths_create_private_files_without_chmodding_existing_files() {
        let root =
            std::env::temp_dir().join(format!("pockettrace-explicit-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("nested/store.db");
        let store = SqliteStore::open_or_create(&path).unwrap();
        drop(store);
        assert_eq!(
            std::fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let store = SqliteStore::open_or_create(&path).unwrap();
        drop(store);
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn default_database_rejects_group_or_other_access() {
        let root =
            std::env::temp_dir().join(format!("pockettrace-access-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let path = root.join(".pockettrace/pockettrace.db");
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"").unwrap();
        std::fs::set_permissions(
            path.parent().unwrap(),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        assert!(
            super::check_default_writable(&std::fs::metadata(path.parent().unwrap()).unwrap())
                .is_err()
        );
        std::fs::set_permissions(
            path.parent().unwrap(),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(super::check_default_writable(&std::fs::metadata(&path).unwrap()).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn default_path_rejects_symlink_directory() {
        let root = std::env::temp_dir().join(format!("pockettrace-symlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        let linked = root.join(".pockettrace");
        std::os::unix::fs::symlink(&real, &linked).unwrap();
        assert!(prepare_default_database(&linked.join("pockettrace.db")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! The OpenCrate library database (SQLite).
//!
//! Schema changes are numbered SQL migrations in `migrations/`; the applied version is stored in
//! `PRAGMA user_version`. Migrations are append-only: never edit a released migration, add a new one.

mod history;
mod nodes;
mod tracks;

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

pub use history::{History, HistoryInfo};

use crate::{Error, Result};

/// Migration `n` (1-based) brings the schema from version `n - 1` to `n`.
const MIGRATIONS: &[&str] = &[
    include_str!("migrations/0001_initial.sql"),
    include_str!("migrations/0002_smart_playlists.sql"),
    include_str!("migrations/0003_energy.sql"),
];

/// Schema version this build reads and writes.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// An open OpenCrate library.
pub struct Library {
    conn: Connection,
}

impl Library {
    /// Opens (or creates) the library at `path` and applies pending migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn, Some(path))
    }

    /// A temporary library, used by tests and dry runs.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, None)
    }

    /// `path`: the library file; an existing library gets a backup before its schema is upgraded,
    /// so the previous OpenCrate version can still open that copy.
    fn init(conn: Connection, path: Option<&Path>) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let lib = Self { conn };
        let current = lib.schema_version()?;
        if let Some(path) = path
            && current > 0
            && current < SCHEMA_VERSION
        {
            let info = crate::backup::create(
                &lib,
                &crate::backup::dir_for(path),
                &format!("before_schema_{SCHEMA_VERSION}"),
            )?;
            tracing::info!(backup = %info.path.display(), "backup before library upgrade");
        }
        lib.migrate()?;
        Ok(lib)
    }

    /// Default location: `<data dir>/OpenCrate/library.sqlite`
    /// (Linux `~/.local/share`, macOS `~/Library/Application Support`, Windows `%APPDATA%`).
    pub fn default_path() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("OpenCrate").join("library.sqlite"))
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    fn migrate(&self) -> Result<()> {
        let current = self.schema_version()?;
        if current > SCHEMA_VERSION {
            return Err(Error::SchemaTooNew {
                found: current,
                supported: SCHEMA_VERSION,
            });
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
            let version = i as i64 + 1;
            self.transaction(|lib| {
                lib.conn.execute_batch(sql)?;
                lib.conn.pragma_update(None, "user_version", version)?;
                Ok(())
            })?;
            tracing::info!(version, "applied library migration");
        }
        Ok(())
    }

    /// Runs `f` atomically. Nested calls are allowed (implemented with savepoints).
    pub fn transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("SAVEPOINT opencrate_tx")?;
        match f(self) {
            Ok(value) => {
                self.conn.execute_batch("RELEASE opencrate_tx")?;
                Ok(value)
            }
            Err(e) => {
                // Keep the original error even if the rollback fails.
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO opencrate_tx; RELEASE opencrate_tx");
                Err(e)
            }
        }
    }

    /// Low-level access for importers/exporters that need custom queries.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_library_is_at_latest_version() {
        let lib = Library::open_in_memory().unwrap();
        assert_eq!(lib.schema_version().unwrap(), SCHEMA_VERSION);
        let fk: i64 = lib
            .conn
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }

    #[test]
    fn reopening_a_file_keeps_data_and_does_not_remigrate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/lib.sqlite");
        {
            let lib = Library::open(&path).unwrap();
            lib.insert_track(&crate::model::Track::new("/a.mp3"))
                .unwrap();
        }
        let lib = Library::open(&path).unwrap();
        assert_eq!(lib.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(lib.tracks().unwrap().len(), 1);
    }

    #[test]
    fn backup_before_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.sqlite");
        // A library as the first release wrote it.
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        drop(conn);
        let lib = Library::open(&path).unwrap();
        assert_eq!(lib.schema_version().unwrap(), SCHEMA_VERSION);
        let backups = crate::backup::list(&crate::backup::dir_for(&path)).unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].reason, format!("before_schema_{SCHEMA_VERSION}"));
        let old = Connection::open(&backups[0].path).unwrap();
        let v: i64 = old
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, 1);
        // Up to date: no further backup; a new library gets none either.
        drop(lib);
        drop(Library::open(&path).unwrap());
        drop(Library::open(dir.path().join("new.sqlite")).unwrap());
        assert_eq!(
            crate::backup::list(&crate::backup::dir_for(&path))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn refuses_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.sqlite");
        drop(Library::open(&path).unwrap());
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(conn);
        assert!(matches!(
            Library::open(&path),
            Err(Error::SchemaTooNew { .. })
        ));
    }

    #[test]
    fn failed_transaction_rolls_back_nested() {
        let lib = Library::open_in_memory().unwrap();
        let res: Result<()> = lib.transaction(|lib| {
            lib.insert_track(&crate::model::Track::new("/a.mp3"))?;
            lib.transaction(|lib| {
                lib.insert_track(&crate::model::Track::new("/b.mp3"))?;
                Ok(())
            })?;
            Err(Error::Invalid("abort".into()))
        });
        assert!(res.is_err());
        assert!(lib.tracks().unwrap().is_empty());
    }
}

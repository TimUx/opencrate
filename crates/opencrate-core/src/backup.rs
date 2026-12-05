// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of the library file, made automatically before large changes and on request.
//!
//! A backup is a complete, compact SQLite file written with `VACUUM INTO` while the library stays
//! open. Backups live in a `backups` folder next to the library, named
//! `library-YYYY-MM-DD_HH-MM-SS-<reason>.sqlite` (UTC). Automatic backups beyond the newest
//! [`KEEP_AUTOMATIC`] are deleted; manual ones are kept until the user deletes them.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::db::{Library, now};
use crate::import::util::{civil_from_days, days_from_civil};
use crate::{Error, Result};

/// Automatic backups kept.
pub const KEEP_AUTOMATIC: usize = 10;
/// Reason of backups the user made; these are never pruned.
pub const MANUAL: &str = "manual";
/// A daily backup is made when the newest one is older than this.
const DAILY_SECS: i64 = 20 * 3600;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BackupInfo {
    pub path: PathBuf,
    /// Unix seconds.
    pub created: i64,
    pub size: u64,
    /// Why it was made: `manual`, `daily`, `import`, `merge_duplicates`, `before_restore` …
    pub reason: String,
}

/// The backup folder for the library at `library_path`.
pub fn dir_for(library_path: &Path) -> PathBuf {
    library_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups")
}

fn stamp(secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// `(created, reason)` from a backup file name.
fn parse_name(name: &str) -> Option<(i64, String)> {
    let rest = name.strip_prefix("library-")?.strip_suffix(".sqlite")?;
    let (date, rest) = rest.split_once('_')?;
    let mut ymd = date.split('-');
    let y: i64 = ymd.next()?.parse().ok()?;
    let m: u32 = ymd.next()?.parse().ok()?;
    let d: u32 = ymd.next()?.parse().ok()?;
    let mut parts = rest.splitn(4, '-');
    let h: i64 = parts.next()?.parse().ok()?;
    let mi: i64 = parts.next()?.parse().ok()?;
    let s: i64 = parts.next()?.parse().ok()?;
    let reason = parts.next().unwrap_or("").to_string();
    Some((
        days_from_civil(y, m, d) * 86_400 + h * 3600 + mi * 60 + s,
        reason,
    ))
}

fn clean_reason(reason: &str) -> String {
    let r: String = reason
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if r.is_empty() { MANUAL.into() } else { r }
}

/// Writes a backup of `lib` into `dir`.
pub fn create(lib: &Library, dir: &Path, reason: &str) -> Result<BackupInfo> {
    std::fs::create_dir_all(dir)?;
    let reason = clean_reason(reason);
    let created = now();
    let mut path = dir.join(format!("library-{}-{reason}.sqlite", stamp(created)));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("library-{}-{reason}-{n}.sqlite", stamp(created)));
        n += 1;
    }
    let target = path
        .to_str()
        .ok_or_else(|| Error::Invalid(format!("backup path {} is not UTF-8", path.display())))?;
    lib.connection().execute("VACUUM INTO ?1", [target])?;
    let size = std::fs::metadata(&path)?.len();
    Ok(BackupInfo {
        path,
        created,
        size,
        reason,
    })
}

/// All backups in `dir`, newest first.
pub fn list(dir: &Path) -> Result<Vec<BackupInfo>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((created, reason)) = name.to_str().and_then(parse_name) else {
            continue;
        };
        let size = entry.metadata().map_or(0, |m| m.len());
        out.push(BackupInfo {
            path: entry.path(),
            created,
            size,
            // `import-2` (second backup in the same second) → `import`
            reason: reason
                .rsplit_once('-')
                .filter(|(_, n)| n.parse::<u32>().is_ok())
                .map_or(reason.clone(), |(r, _)| r.to_string()),
        });
    }
    out.sort_by(|a, b| b.created.cmp(&a.created).then(b.path.cmp(&a.path)));
    Ok(out)
}

/// Deletes automatic backups beyond the newest `keep`. Returns how many were deleted.
pub fn prune(dir: &Path, keep: usize) -> Result<usize> {
    let mut removed = 0;
    for b in list(dir)?
        .into_iter()
        .filter(|b| b.reason != MANUAL)
        .skip(keep)
    {
        std::fs::remove_file(&b.path)?;
        removed += 1;
    }
    Ok(removed)
}

/// Automatic backup before a large change: create, then prune old automatic ones.
pub fn automatic(lib: &Library, dir: &Path, reason: &str) -> Result<BackupInfo> {
    let info = create(lib, dir, reason)?;
    prune(dir, KEEP_AUTOMATIC)?;
    Ok(info)
}

/// Makes the daily backup if the newest backup is older than about a day (or there is none).
pub fn daily(lib: &Library, dir: &Path) -> Result<Option<BackupInfo>> {
    let newest = list(dir)?.first().map(|b| b.created);
    if newest.is_some_and(|t| now() - t < DAILY_SECS) {
        return Ok(None);
    }
    // An empty, new library needs no backup.
    if lib.stats()?.tracks == 0 {
        return Ok(None);
    }
    automatic(lib, dir, "daily").map(Some)
}

/// Replaces the library file at `library_path` with the backup. Every connection to the library
/// must be closed first. The backup is checked before anything is replaced.
pub fn restore(backup: &Path, library_path: &Path) -> Result<()> {
    {
        let conn = rusqlite::Connection::open_with_flags(
            backup,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let ok: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        let tracks: rusqlite::Result<i64> =
            conn.query_row("SELECT count(*) FROM tracks", [], |r| r.get(0));
        if ok != "ok" || tracks.is_err() {
            return Err(Error::Invalid(format!(
                "{} is not an intact OpenCrate library",
                backup.display()
            )));
        }
    }
    let tmp = library_path.with_extension("sqlite.restoring");
    std::fs::copy(backup, &tmp)?;
    for ext in ["sqlite-wal", "sqlite-shm"] {
        let side = library_path.with_extension(ext);
        if side.exists() {
            std::fs::remove_file(side)?;
        }
    }
    std::fs::rename(&tmp, library_path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("opencrate-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_round_trip() {
        let t = days_from_civil(2026, 12, 5) * 86_400 + 13 * 3600 + 4 * 60 + 5;
        assert_eq!(stamp(t), "2026-12-05_13-04-05");
        assert_eq!(
            parse_name("library-2026-12-05_13-04-05-merge_duplicates.sqlite"),
            Some((t, "merge_duplicates".into()))
        );
        assert_eq!(parse_name("notes.txt"), None);
    }

    #[test]
    fn create_prune_and_restore() {
        let root = scratch("cycle");
        let path = root.join("library.sqlite");
        let dir = dir_for(&path);
        let lib = Library::open(&path).unwrap();
        let id = lib.insert_track(&Track::new("/a.mp3")).unwrap();

        let manual = create(&lib, &dir, "manual").unwrap();
        for _ in 0..3 {
            automatic(&lib, &dir, "import").unwrap();
        }
        assert_eq!(list(&dir).unwrap().len(), 4);
        assert_eq!(prune(&dir, 1).unwrap(), 2);
        let left = list(&dir).unwrap();
        assert_eq!(left.len(), 2);
        assert!(left.iter().any(|b| b.path == manual.path));
        assert!(
            left.iter()
                .all(|b| b.reason == "manual" || b.reason == "import")
        );

        // Change the library, restore the manual backup.
        lib.delete_track(id).unwrap();
        lib.insert_track(&Track::new("/b.mp3")).unwrap();
        drop(lib);
        restore(&manual.path, &path).unwrap();
        let lib = Library::open(&path).unwrap();
        let paths: Vec<String> = lib.tracks().unwrap().into_iter().map(|t| t.path).collect();
        assert_eq!(paths, ["/a.mp3"]);

        // Garbage is refused and the library stays.
        let junk = root.join("junk.sqlite");
        std::fs::write(&junk, b"not a database").unwrap();
        drop(lib);
        assert!(restore(&junk, &path).is_err());
        assert_eq!(Library::open(&path).unwrap().tracks().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn daily_only_once() {
        let root = scratch("daily");
        let path = root.join("library.sqlite");
        let dir = dir_for(&path);
        let lib = Library::open(&path).unwrap();
        assert!(daily(&lib, &dir).unwrap().is_none(), "empty library");
        lib.insert_track(&Track::new("/a.mp3")).unwrap();
        assert!(daily(&lib, &dir).unwrap().is_some());
        assert!(daily(&lib, &dir).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}

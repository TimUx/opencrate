// SPDX-License-Identifier: GPL-3.0-or-later
//! Copying audio files to the target, skipping files that are already up to date.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use super::ExportReport;
use crate::Result;
use crate::import::{Warning, WarningKind};

/// FAT stores modification times with 2 s resolution.
const MTIME_TOLERANCE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileCopy {
    pub source: PathBuf,
    pub dest: PathBuf,
    /// Size of the source file (0 if it does not exist).
    pub size: u64,
    /// `false` when the destination already has the same size and modification time.
    pub needed: bool,
}

impl FileCopy {
    pub(crate) fn new(source: PathBuf, dest: PathBuf) -> Self {
        Self {
            source,
            dest,
            size: 0,
            needed: false,
        }
    }

    /// Fills `size` and `needed` from the file system. `compare_size: false` for copies that
    /// OpenCrate modifies after copying (Serato tags): only the modification time counts.
    pub(crate) fn check(&mut self, compare_size: bool) {
        let Ok(src) = fs::metadata(&self.source) else {
            self.size = 0;
            self.needed = false; // missing source – reported as warning by the planner
            return;
        };
        self.size = src.len();
        self.needed = !up_to_date(&src, &self.dest, compare_size);
    }
}

fn up_to_date(src: &fs::Metadata, dest: &Path, compare_size: bool) -> bool {
    let Ok(dst) = fs::metadata(dest) else {
        return false;
    };
    if compare_size && dst.len() != src.len() {
        return false;
    }
    match (src.modified(), dst.modified()) {
        (Ok(a), Ok(b)) => diff(a, b) <= MTIME_TOLERANCE,
        _ => false,
    }
}

fn diff(a: SystemTime, b: SystemTime) -> Duration {
    a.duration_since(b)
        .or_else(|_| b.duration_since(a))
        .unwrap_or_default()
}

/// Reported to the UI before each file.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub file_index: usize,
    pub file_count: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: PathBuf,
}

pub(crate) fn copy_all(
    copies: &[FileCopy],
    report: &mut ExportReport,
    progress: &mut dyn FnMut(&Progress) -> bool,
) -> Result<()> {
    let todo: Vec<&FileCopy> = copies.iter().filter(|c| c.needed).collect();
    report.files_up_to_date = copies.iter().filter(|c| !c.needed && c.size > 0).count();
    let bytes_total = todo.iter().map(|c| c.size).sum();
    for (i, c) in todo.iter().enumerate() {
        let p = Progress {
            file_index: i,
            file_count: todo.len(),
            bytes_done: report.bytes_copied,
            bytes_total,
            current: c.source.clone(),
        };
        if !progress(&p) {
            report.cancelled = true;
            return Ok(());
        }
        match copy_one(&c.source, &c.dest) {
            Ok(n) => {
                report.files_copied += 1;
                report.bytes_copied += n;
            }
            Err(e) => report.warnings.push(Warning::new(
                WarningKind::CopyFailed,
                format!("{} → {}: {e}", c.source.display(), c.dest.display()),
            )),
        }
    }
    Ok(())
}

/// Copies via `<dest>.opencrate-part` and renames, so an interrupted copy never leaves a
/// truncated file under the final name. The modification time is copied for later
/// "only changed files" checks.
fn copy_one(source: &Path, dest: &Path) -> io::Result<u64> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut part = dest.as_os_str().to_owned();
    part.push(".opencrate-part");
    let part = PathBuf::from(part);
    let result = (|| {
        let n = fs::copy(source, &part)?;
        if let Ok(mtime) = fs::metadata(source).and_then(|m| m.modified()) {
            let f = fs::OpenOptions::new().write(true).open(&part)?;
            f.set_modified(mtime)?;
            f.sync_all()?;
        }
        fs::rename(&part, dest)?;
        Ok(n)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_changed_files() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.mp3");
        fs::write(&src, b"audio").unwrap();
        let dest = dir.path().join("stick/Music/a.mp3");

        let mut c = FileCopy::new(src.clone(), dest.clone());
        c.check(true);
        assert!(c.needed && c.size == 5);

        let mut report = ExportReport::default();
        copy_all(std::slice::from_ref(&c), &mut report, &mut |_| true).unwrap();
        assert_eq!((report.files_copied, report.bytes_copied), (1, 5));
        assert_eq!(fs::read(&dest).unwrap(), b"audio");

        c.check(true);
        assert!(!c.needed, "same size and mtime");

        fs::write(&src, b"longer audio").unwrap();
        c.check(true);
        assert!(c.needed, "size changed");
    }

    #[test]
    fn cancel_stops_before_copying() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.mp3");
        fs::write(&src, b"x").unwrap();
        let mut c = FileCopy::new(src, dir.path().join("out/a.mp3"));
        c.check(true);
        let mut report = ExportReport::default();
        copy_all(&[c], &mut report, &mut |_| false).unwrap();
        assert!(report.cancelled);
        assert_eq!(report.files_copied, 0);
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! Watch folders: music folders whose new audio files are imported automatically.
//!
//! There is no file-system watcher; the app looks at start-up and every few minutes. A look walks
//! the folders (cheap), and only files whose path is not in the library yet are read and
//! imported. Their crates are added to the existing ones of earlier imports (same names at the
//! same place), so a crate per folder keeps growing with the folder.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::Result;
use crate::db::Library;
use crate::import::folder::{self, FolderLists};
use crate::import::{self, ImportOptions, ImportedLibrary};

/// New files found in the watch folders, ready to import.
#[derive(Debug, Default)]
pub struct Found {
    pub imports: Vec<ImportedLibrary>,
    /// Watch folders that do not exist (unplugged drive?).
    pub unavailable: Vec<PathBuf>,
}

impl Found {
    pub fn tracks(&self) -> usize {
        self.imports.iter().map(|i| i.tracks.len()).sum()
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct WatchReport {
    pub folders: usize,
    pub tracks_added: usize,
    pub unavailable: Vec<PathBuf>,
}

/// Looks for audio files below `folders` that are not in the library; changes nothing.
pub fn find_new(lib: &Library, folders: &[PathBuf], lists: FolderLists) -> Result<Found> {
    let known: HashSet<PathBuf> = lib
        .tracks()?
        .into_iter()
        .map(|t| PathBuf::from(t.path))
        .collect();
    let mut found = Found::default();
    for dir in folders {
        if !dir.is_dir() {
            found.unavailable.push(dir.clone());
            continue;
        }
        let keep = |p: &Path| !known.contains(p);
        // Cheap pre-check: most looks find nothing new.
        let root = dir.canonicalize()?;
        if folder::audio_files(&root).iter().all(|p| !keep(p)) {
            continue;
        }
        let imported = folder::read_where(&root, lists, &keep)?;
        if !imported.tracks.is_empty() {
            found.imports.push(imported);
        }
    }
    Ok(found)
}

/// Imports what [`find_new`] found (atomically).
pub fn import(lib: &Library, found: &Found, folders: usize) -> Result<WatchReport> {
    let opts = ImportOptions {
        append_to_lists: true,
        ..Default::default()
    };
    lib.transaction(|lib| {
        let mut report = WatchReport {
            folders,
            unavailable: found.unavailable.clone(),
            ..Default::default()
        };
        for imported in &found.imports {
            report.tracks_added += import::apply(lib, imported, &opts)?.tracks_added;
        }
        Ok(report)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_only_new_files_and_grows_the_crates() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/audio");
        let root = std::env::temp_dir().join(format!("opencrate-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let music = root.join("Music");
        std::fs::create_dir_all(music.join("House")).unwrap();
        std::fs::copy(fixtures.join("loop_124_am.mp3"), music.join("House/a.mp3")).unwrap();

        let lib = Library::open_in_memory().unwrap();
        let folders = vec![music.clone(), root.join("Unplugged")];
        let found = find_new(&lib, &folders, FolderLists::Tree).unwrap();
        assert_eq!(found.tracks(), 1);
        assert_eq!(found.unavailable, [root.join("Unplugged")]);
        assert_eq!(import(&lib, &found, 2).unwrap().tracks_added, 1);

        // Nothing new: nothing to do.
        assert_eq!(
            find_new(&lib, &folders, FolderLists::Tree)
                .unwrap()
                .tracks(),
            0
        );

        // A new file in the same folder lands in the same crate, next to the first one.
        std::fs::copy(
            fixtures.join("loop_124_am.flac"),
            music.join("House/b.flac"),
        )
        .unwrap();
        let found = find_new(&lib, &folders, FolderLists::Tree).unwrap();
        assert_eq!(found.tracks(), 1);
        import(&lib, &found, 2).unwrap();
        assert_eq!(lib.tracks().unwrap().len(), 2);
        let music_node = lib.find_child_node(None, "Music", crate::model::NodeKind::Folder);
        let house = lib
            .all_nodes()
            .unwrap()
            .into_iter()
            .find(|n| n.name == "House")
            .unwrap();
        assert_eq!(
            lib.node_tracks(house.id).unwrap().len(),
            2,
            "{music_node:?}"
        );
        assert_eq!(
            lib.all_nodes()
                .unwrap()
                .iter()
                .filter(|n| n.name == "House")
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

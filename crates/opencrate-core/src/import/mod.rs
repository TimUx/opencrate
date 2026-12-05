// SPDX-License-Identifier: GPL-3.0-or-later
//! Importers for other DJ applications.
//!
//! Every importer only *reads* the foreign library and produces an [`ImportedLibrary`]
//! (usable as preview). [`apply`] then merges it into the OpenCrate library in one transaction.

pub mod folder;
pub mod m3u;
pub mod mixxx;
pub mod rekordbox;
pub mod traktor;
pub(crate) mod util;

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

use crate::Result;
use crate::db::Library;
use crate::model::{BeatMarker, Cue, NodeId, NodeKind, Track, TrackId};

pub use util::{Warning, WarningKind};

/// A track as read from another application.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedTrack {
    /// Stable id in the source application (Mixxx library id, Traktor path key, …).
    pub external_id: String,
    /// `id` is unused; `path` is the local absolute path.
    pub track: Track,
    pub cues: Vec<Cue>,
    pub beat_markers: Vec<BeatMarker>,
}

/// Folder, playlist or crate from the source; `tracks` are indices into `ImportedLibrary::tracks`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedNode {
    pub name: String,
    pub kind: NodeKind,
    pub children: Vec<ImportedNode>,
    pub tracks: Vec<usize>,
}

impl ImportedNode {
    pub fn folder(name: impl Into<String>, children: Vec<ImportedNode>) -> Self {
        Self {
            name: name.into(),
            kind: NodeKind::Folder,
            children,
            tracks: Vec::new(),
        }
    }

    pub fn list(name: impl Into<String>, kind: NodeKind, tracks: Vec<usize>) -> Self {
        Self {
            name: name.into(),
            kind,
            children: Vec::new(),
            tracks,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedLibrary {
    /// Source application id: `mixxx`, `traktor`, `rekordbox`, `m3u`, `folder`.
    pub app: &'static str,
    pub tracks: Vec<ImportedTrack>,
    pub nodes: Vec<ImportedNode>,
    pub warnings: Vec<Warning>,
}

/// Counts for the import preview ("142 tracks, 12 playlists, 380 hot cues found").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ImportSummary {
    pub tracks: usize,
    pub missing_files: usize,
    pub hot_cues: usize,
    pub cues: usize,
    pub beatgrids: usize,
    pub playlists: usize,
    pub crates: usize,
    pub folders: usize,
}

impl ImportedLibrary {
    pub fn summary(&self) -> ImportSummary {
        let mut s = ImportSummary {
            tracks: self.tracks.len(),
            missing_files: self.tracks.iter().filter(|t| t.track.missing).count(),
            hot_cues: self
                .tracks
                .iter()
                .flat_map(|t| &t.cues)
                .filter(|c| c.slot.is_some())
                .count(),
            cues: self.tracks.iter().map(|t| t.cues.len()).sum(),
            beatgrids: self
                .tracks
                .iter()
                .filter(|t| !t.beat_markers.is_empty())
                .count(),
            ..Default::default()
        };
        fn walk(nodes: &[ImportedNode], s: &mut ImportSummary) {
            for n in nodes {
                match n.kind {
                    NodeKind::Folder => s.folders += 1,
                    NodeKind::Playlist => s.playlists += 1,
                    NodeKind::Crate => s.crates += 1,
                }
                walk(&n.children, s);
            }
        }
        walk(&self.nodes, &mut s);
        s
    }

    /// Marks tracks whose file does not exist on this computer and records a warning for each.
    pub(crate) fn check_files(&mut self) {
        for t in &mut self.tracks {
            if !Path::new(&t.track.path).is_file() {
                t.track.missing = true;
                self.warnings
                    .push(Warning::new(WarningKind::MissingFile, t.track.path.clone()));
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Put all imported folders/playlists/crates into this top-level folder (created if needed).
    pub into_folder: Option<String>,
    /// For tracks that already exist: replace their cues and beatgrid with the imported ones
    /// (only when the import has any). Metadata is always merged.
    pub replace_cues: bool,
    /// Add the imported tracks to existing playlists/crates instead of replacing their contents
    /// (watch folders import only the new files).
    pub append_to_lists: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub summary: ImportSummary,
    pub tracks_added: usize,
    pub tracks_updated: usize,
    pub nodes_created: usize,
    pub nodes_updated: usize,
}

/// Merges an imported library into `lib` (atomically).
///
/// Tracks are matched by source id first, then by path. Existing tracks keep their own values
/// where the import has none; a locked BPM is never changed. Playlists/crates with the same name
/// at the same place are updated instead of duplicated.
pub fn apply(
    lib: &Library,
    imported: &ImportedLibrary,
    opts: &ImportOptions,
) -> Result<ImportReport> {
    lib.transaction(|lib| {
        let mut report = ImportReport {
            summary: imported.summary(),
            ..Default::default()
        };
        let mut ids: Vec<TrackId> = Vec::with_capacity(imported.tracks.len());
        let mut by_path: HashMap<&str, TrackId> = HashMap::new();

        for it in &imported.tracks {
            let existing = match lib.track_id_by_source(imported.app, &it.external_id)? {
                Some(id) => lib.track(id)?,
                None => lib.track_by_path(&it.track.path)?,
            };
            let id = match existing {
                Some(old) => {
                    let merged = merge_track(&old, &it.track);
                    lib.update_track(&merged)?;
                    // Cues/grid: take the imported ones when asked to, or when we have none yet.
                    if !it.cues.is_empty() && (opts.replace_cues || lib.cues(old.id)?.is_empty()) {
                        lib.set_cues(old.id, &it.cues)?;
                    }
                    if !it.beat_markers.is_empty()
                        && !old.bpm_locked
                        && (opts.replace_cues || lib.beat_markers(old.id)?.is_empty())
                    {
                        lib.set_beat_markers(old.id, &it.beat_markers)?;
                    }
                    report.tracks_updated += 1;
                    old.id
                }
                None => {
                    // Two source entries may point to the same file.
                    if let Some(&id) = by_path.get(it.track.path.as_str()) {
                        id
                    } else {
                        let id = lib.insert_track(&it.track)?;
                        lib.set_cues(id, &it.cues)?;
                        lib.set_beat_markers(id, &it.beat_markers)?;
                        report.tracks_added += 1;
                        id
                    }
                }
            };
            lib.set_track_source(id, imported.app, &it.external_id)?;
            by_path.insert(&it.track.path, id);
            ids.push(id);
        }

        let parent = match &opts.into_folder {
            Some(name) => Some(ensure_node(lib, None, name, NodeKind::Folder, &mut report)?),
            None => None,
        };
        store_nodes(
            lib,
            parent,
            &imported.nodes,
            &ids,
            opts.append_to_lists,
            &mut report,
        )?;
        Ok(report)
    })
}

fn merge_track(old: &Track, new: &Track) -> Track {
    fn pick(old: &str, new: &str) -> String {
        if new.is_empty() { old } else { new }.to_string()
    }
    Track {
        id: old.id,
        path: new.path.clone(),
        title: pick(&old.title, &new.title),
        artist: pick(&old.artist, &new.artist),
        album: pick(&old.album, &new.album),
        genre: pick(&old.genre, &new.genre),
        comment: pick(&old.comment, &new.comment),
        year: new.year.or(old.year),
        track_no: new.track_no.or(old.track_no),
        duration_sec: new.duration_sec.or(old.duration_sec),
        bitrate: new.bitrate.or(old.bitrate),
        samplerate: new.samplerate.or(old.samplerate),
        file_size: new.file_size.or(old.file_size),
        file_mtime: new.file_mtime.or(old.file_mtime),
        bpm: if old.bpm_locked {
            old.bpm
        } else {
            new.bpm.or(old.bpm)
        },
        bpm_locked: old.bpm_locked || new.bpm_locked,
        key: new.key.or(old.key),
        rating: if new.rating > 0 {
            new.rating
        } else {
            old.rating
        },
        color: new.color.or(old.color),
        energy: new.energy.or(old.energy),
        date_added: old.date_added,
        analyzed_at: old.analyzed_at,
        missing: new.missing,
    }
}

fn ensure_node(
    lib: &Library,
    parent: Option<NodeId>,
    name: &str,
    kind: NodeKind,
    report: &mut ImportReport,
) -> Result<NodeId> {
    Ok(match lib.find_child_node(parent, name, kind)? {
        Some(n) => {
            report.nodes_updated += 1;
            n.id
        }
        None => {
            report.nodes_created += 1;
            lib.create_node(parent, name, kind)?
        }
    })
}

fn store_nodes(
    lib: &Library,
    parent: Option<NodeId>,
    nodes: &[ImportedNode],
    ids: &[TrackId],
    append: bool,
    report: &mut ImportReport,
) -> Result<()> {
    for n in nodes {
        let name = if n.name.trim().is_empty() {
            "Unnamed"
        } else {
            &n.name
        };
        let id = ensure_node(lib, parent, name, n.kind, report)?;
        if n.kind.holds_tracks() {
            let tracks: Vec<TrackId> = n
                .tracks
                .iter()
                .filter_map(|&i| ids.get(i).copied())
                .collect();
            if append {
                lib.add_tracks_to_node(id, &tracks)?;
            } else {
                lib.set_node_tracks(id, &tracks)?;
            }
        }
        store_nodes(lib, Some(id), &n.children, ids, append, report)?;
    }
    Ok(())
}

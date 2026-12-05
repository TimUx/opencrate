// SPDX-License-Identifier: GPL-3.0-or-later
//! Importer for plain audio files in a local folder (no DJ application involved).
//!
//! Walks the folder recursively, reads the tags of every audio file (title, artist, album, genre,
//! comment, year, track number, BPM, key) and the stream properties. Depending on
//! [`FolderLists`] the folder structure becomes crates, one crate, or no lists at all.
//! Hidden files and folders (`.name`) are skipped; symbolic links to folders are not followed.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{ItemKey, Tag};
use rayon::prelude::*;
use serde::Deserialize;

use super::util::{Warning, WarningKind, parse_track_no, parse_year};
use super::{ImportedLibrary, ImportedNode, ImportedTrack};
use crate::Result;
use crate::model::{NodeKind, Track};

/// File extensions OpenCrate imports (the ones the analysis can decode).
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "aif", "aiff", "m4a", "mp4", "aac", "alac", "ogg",
];

/// Which lists a folder import creates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderLists {
    /// One crate per folder that contains audio files; folders with sub-folders become folders.
    #[default]
    Tree,
    /// One crate, named after the imported folder, with all tracks.
    Single,
    /// Tracks only.
    None,
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// All audio files below `root`, in import order (hidden entries and folder links skipped).
pub fn audio_files(root: &Path) -> Vec<PathBuf> {
    let mut warnings = Vec::new();
    let mut out = Vec::new();
    scan(root, "", &mut warnings).collect(&mut out);
    out
}

/// Reads all audio files below `root` (or `root` itself when it is a file).
pub fn read(root: &Path, lists: FolderLists) -> Result<ImportedLibrary> {
    read_where(root, lists, &|_| true)
}

/// Like [`read`], but only for the files `keep` accepts (lists contain only those files).
pub fn read_where(
    root: &Path,
    lists: FolderLists,
    keep: &(dyn Fn(&Path) -> bool + Sync),
) -> Result<ImportedLibrary> {
    let mut out = ImportedLibrary {
        app: "folder",
        ..Default::default()
    };
    // Tracks need absolute paths ("." or "Music" from the command line).
    let root = &root.canonicalize()?;
    let meta = std::fs::metadata(root)?;
    let name = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned());

    let mut tree = if meta.is_dir() {
        scan(root, &name, &mut out.warnings)
    } else {
        Dir {
            name: name.clone(),
            files: vec![root.to_path_buf()],
            dirs: Vec::new(),
        }
    };
    tree.retain(keep);

    // Flatten in tree order, then read the tags in parallel.
    let mut paths = Vec::new();
    tree.collect(&mut paths);
    let read: Vec<(ImportedTrack, Option<Warning>)> =
        paths.par_iter().map(|p| read_track(p)).collect();
    for (t, w) in read {
        out.tracks.push(t);
        out.warnings.extend(w);
    }

    match lists {
        FolderLists::Tree => {
            let mut next = 0;
            if let Some(node) = tree.node(&mut next) {
                out.nodes.push(node);
            }
        }
        FolderLists::Single if !out.tracks.is_empty() => {
            out.nodes.push(ImportedNode::list(
                name,
                NodeKind::Crate,
                (0..out.tracks.len()).collect(),
            ));
        }
        _ => {}
    }
    if out.tracks.is_empty() {
        out.warnings.push(Warning::new(
            WarningKind::Skipped,
            format!("no audio files found in {}", root.display()),
        ));
    }
    Ok(out)
}

/// A scanned folder with its audio files and its non-empty sub-folders, both sorted by name.
struct Dir {
    name: String,
    files: Vec<PathBuf>,
    dirs: Vec<Dir>,
}

impl Dir {
    /// Keeps the files `keep` accepts and drops folders left empty.
    fn retain(&mut self, keep: &(dyn Fn(&Path) -> bool + Sync)) {
        self.files.retain(|f| keep(f));
        for d in &mut self.dirs {
            d.retain(keep);
        }
        self.dirs
            .retain(|d| !d.files.is_empty() || !d.dirs.is_empty());
    }

    fn collect(&self, out: &mut Vec<PathBuf>) {
        out.extend(self.files.iter().cloned());
        for d in &self.dirs {
            d.collect(out);
        }
    }

    /// Node for this folder; `next` is the index of its first track (same order as `collect`).
    fn node(&self, next: &mut usize) -> Option<ImportedNode> {
        let own: Vec<usize> = (*next..*next + self.files.len()).collect();
        *next += self.files.len();
        let children: Vec<ImportedNode> = self.dirs.iter().filter_map(|d| d.node(next)).collect();
        match (own.is_empty(), children.is_empty()) {
            (true, true) => None,
            (false, true) => Some(ImportedNode::list(&self.name, NodeKind::Crate, own)),
            (true, false) => Some(ImportedNode::folder(&self.name, children)),
            // Files next to sub-folders: a crate with the folder's own files comes first.
            (false, false) => {
                let mut all = vec![ImportedNode::list(&self.name, NodeKind::Crate, own)];
                all.extend(children);
                Some(ImportedNode::folder(&self.name, all))
            }
        }
    }
}

fn scan(dir: &Path, name: &str, warnings: &mut Vec<Warning>) -> Dir {
    let mut out = Dir {
        name: name.to_string(),
        files: Vec::new(),
        dirs: Vec::new(),
    };
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            warnings.push(Warning::new(
                WarningKind::Skipped,
                format!("{}: {e}", dir.display()),
            ));
            return out;
        }
    };
    let mut entries: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| natural_key(&e.file_name().to_string_lossy()));
    for e in entries {
        let fname = e.file_name().to_string_lossy().into_owned();
        if fname.starts_with('.') {
            continue;
        }
        // DirEntry::file_type does not follow symbolic links: linked folders are skipped,
        // linked files are taken.
        let Ok(ft) = e.file_type() else { continue };
        let path = e.path();
        if ft.is_dir() {
            let sub = scan(&path, &fname, warnings);
            if !sub.files.is_empty() || !sub.dirs.is_empty() {
                out.dirs.push(sub);
            }
        } else if is_audio_file(&path) && (ft.is_file() || path.is_file()) {
            out.files.push(path);
        }
    }
    out
}

/// Sort key: case-insensitive, numbers compared by value ("2 Track" before "10 Track").
fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut n: u64 = 0;
            while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(u64::from(d));
                chars.next();
            }
            key.push((0, n, String::new()));
        } else {
            let mut text = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_digit() {
                    break;
                }
                text.extend(c.to_lowercase());
                chars.next();
            }
            key.push((1, 0, text));
        }
    }
    key
}

/// Reads one file. Unreadable tags still give a track (title from the file name) plus a warning.
/// Track fields read from one audio file's tags and headers (not stored anywhere).
pub fn track_from_file(path: &Path) -> Track {
    read_track(path).0.track
}

fn read_track(path: &Path) -> (ImportedTrack, Option<Warning>) {
    let p = path.to_string_lossy().into_owned();
    let mut track = Track::new(p.clone());
    let mut warning = None;

    if let Ok(meta) = std::fs::metadata(path) {
        track.file_size = Some(meta.len());
        track.file_mtime = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_secs()).ok());
    }

    match lofty::read_from_path(path) {
        Ok(file) => {
            let props = file.properties();
            let secs = props.duration().as_secs_f64();
            track.duration_sec = (secs > 0.0).then_some(secs);
            track.bitrate = props.audio_bitrate().or(props.overall_bitrate());
            track.samplerate = props.sample_rate();
            if let Some(tag) = file.primary_tag().or(file.first_tag()) {
                apply_tag(&mut track, tag);
            }
        }
        Err(e) => {
            warning = Some(Warning::new(
                WarningKind::Skipped,
                format!("tags not readable, imported without: {p} ({e})"),
            ));
        }
    }

    if track.title.is_empty() {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        // "Artist - Title" is the most common file naming scheme.
        match stem.split_once(" - ") {
            Some((a, t)) if track.artist.is_empty() && !a.trim().is_empty() => {
                track.artist = a.trim().to_string();
                track.title = t.trim().to_string();
            }
            _ => track.title = stem,
        }
    }

    (
        ImportedTrack {
            external_id: p,
            track,
            cues: Vec::new(),
            beat_markers: Vec::new(),
        },
        warning,
    )
}

fn apply_tag(track: &mut Track, tag: &Tag) {
    let text = |k: ItemKey| {
        tag.get_string(k)
            .map(|s| s.trim().trim_matches('\0').to_string())
            .filter(|s| !s.is_empty())
    };
    track.title = text(ItemKey::TrackTitle).unwrap_or_default();
    track.artist = text(ItemKey::TrackArtist).unwrap_or_default();
    track.album = text(ItemKey::AlbumTitle).unwrap_or_default();
    track.genre = text(ItemKey::Genre).unwrap_or_default();
    track.comment = text(ItemKey::Comment).unwrap_or_default();
    track.year = text(ItemKey::Year)
        .or_else(|| text(ItemKey::RecordingDate))
        .and_then(|s| parse_year(&s));
    track.track_no = text(ItemKey::TrackNumber).and_then(|s| parse_track_no(&s));
    track.bpm = text(ItemKey::Bpm)
        .or_else(|| text(ItemKey::IntegerBpm))
        .and_then(|s| s.replace(',', ".").parse::<f64>().ok())
        .filter(|b| (20.0..=400.0).contains(b));
    track.key = text(ItemKey::InitialKey).and_then(|s| s.parse().ok());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/audio/loop_124_am.flac"
    );

    fn names(nodes: &[ImportedNode]) -> Vec<String> {
        nodes
            .iter()
            .map(|n| {
                let kind = match n.kind {
                    NodeKind::Folder => "F",
                    NodeKind::Crate => "C",
                    NodeKind::Playlist => "P",
                };
                if n.children.is_empty() {
                    format!("{kind}:{}{:?}", n.name, n.tracks)
                } else {
                    format!("{kind}:{}({})", n.name, names(&n.children).join(" "))
                }
            })
            .collect()
    }

    fn music() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let m = dir.path().join("Music");
        for d in ["House/Deep", "Techno", "Empty", ".hidden"] {
            fs::create_dir_all(m.join(d)).unwrap();
        }
        for f in [
            "Intro.flac",
            "House/10 Late.flac",
            "House/2 Early.flac",
            "House/Deep/Artist A - Song.flac",
            "Techno/Loop.FLAC",
            "Techno/notes.txt",
            ".hidden/x.flac",
        ] {
            fs::copy(FIXTURE, m.join(f)).unwrap();
        }
        fs::write(m.join("Techno/broken.mp3"), b"not audio").unwrap();
        dir
    }

    #[test]
    fn folder_tree_becomes_crates() {
        let dir = music();
        let lib = read(&dir.path().join("Music"), FolderLists::Tree).unwrap();
        let files: Vec<&str> = lib.tracks.iter().map(|t| t.track.file_name()).collect();
        assert_eq!(
            files,
            [
                "Intro.flac",
                "2 Early.flac",
                "10 Late.flac",
                "Artist A - Song.flac",
                "broken.mp3",
                "Loop.FLAC",
            ]
        );
        assert_eq!(
            names(&lib.nodes),
            ["F:Music(C:Music[0] F:House(C:House[1, 2] C:Deep[3]) C:Techno[4, 5])"]
        );
        let song = &lib.tracks[3].track;
        assert_eq!(
            (song.artist.as_str(), song.title.as_str()),
            ("Artist A", "Song")
        );
        assert!(song.duration_sec.unwrap() > 1.0);
        assert_eq!(song.samplerate, Some(44_100));
        assert!(song.file_size.unwrap() > 0 && song.file_mtime.is_some());
        // The unreadable file is imported with a warning.
        assert_eq!(lib.tracks[4].track.title, "broken");
        assert_eq!(lib.warnings.len(), 1);
        assert!(lib.warnings[0].detail.contains("broken.mp3"));
    }

    #[test]
    fn single_crate_and_tracks_only() {
        let dir = music();
        let root = dir.path().join("Music");
        let one = read(&root, FolderLists::Single).unwrap();
        assert_eq!(names(&one.nodes), ["C:Music[0, 1, 2, 3, 4, 5]"]);
        let none = read(&root, FolderLists::None).unwrap();
        assert!(none.nodes.is_empty());
        assert_eq!(none.tracks.len(), 6);
        let file = read(&root.join("Intro.flac"), FolderLists::Tree).unwrap();
        assert_eq!(names(&file.nodes), ["C:Intro.flac[0]"]);
        // Relative paths are made absolute.
        let rel = read(Path::new("../../tests/fixtures/audio"), FolderLists::None).unwrap();
        assert!(
            rel.tracks
                .iter()
                .all(|t| Path::new(&t.track.path).is_absolute())
        );
    }

    #[test]
    fn tags_are_read() {
        let mut tag = Tag::new(lofty::tag::TagType::VorbisComments);
        tag.insert_text(ItemKey::TrackTitle, "Title".into());
        tag.insert_text(ItemKey::TrackArtist, "Artist".into());
        tag.insert_text(ItemKey::Bpm, "124,5".into());
        tag.insert_text(ItemKey::InitialKey, "8A".into());
        tag.insert_text(ItemKey::RecordingDate, "2019-05-01".into());
        tag.insert_text(ItemKey::TrackNumber, "3/12".into());
        let mut t = Track::new("x");
        apply_tag(&mut t, &tag);
        assert_eq!((t.title.as_str(), t.artist.as_str()), ("Title", "Artist"));
        assert_eq!(t.bpm, Some(124.5));
        assert_eq!(t.key, "8A".parse().ok());
        assert_eq!((t.year, t.track_no), (Some(2019), Some(3)));
    }

    #[test]
    fn natural_order() {
        let mut v = ["b10", "B2", "a", "b1"];
        v.sort_by_key(|s| natural_key(s));
        assert_eq!(v, ["a", "b1", "B2", "b10"]);
    }
}

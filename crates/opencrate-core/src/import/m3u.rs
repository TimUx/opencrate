// SPDX-License-Identifier: GPL-3.0-or-later
//! M3U / M3U8 playlist importer (plain and extended `#EXTM3U` / `#EXTINF`).
//!
//! `.m3u8` is UTF-8; `.m3u` is read as UTF-8 when valid, otherwise as Latin-1 (Windows-1252
//! subset). Relative entries are resolved against the playlist's folder.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use super::util::{Warning, WarningKind, file_url_to_path};
use super::{ImportedLibrary, ImportedNode, ImportedTrack};
use crate::Result;
use crate::model::{NodeKind, Track};

pub fn read(path: &Path) -> Result<ImportedLibrary> {
    let bytes = std::fs::read(path)?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Playlist".into());
    let base = path.parent().unwrap_or(Path::new(""));
    let mut lib = parse(&decode(&bytes), &name, base);
    lib.check_files();
    Ok(lib)
}

fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// True for `/x`, `C:\x`, `C:/x`, `\\server\share`.
fn is_absolute_any_os(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/')
        || p.starts_with("\\\\")
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/'))
}

/// Joins and removes `.`/`..` lexically (the files may not exist on this computer).
fn resolve(base: &Path, entry: &str) -> String {
    if is_absolute_any_os(entry) {
        return if entry.as_bytes().get(1) == Some(&b':') {
            entry.replace('\\', "/")
        } else {
            entry.to_string()
        };
    }
    let joined = base.join(entry.replace('\\', "/"));
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out.to_string_lossy().into_owned()
}

pub fn parse(content: &str, default_name: &str, base: &Path) -> ImportedLibrary {
    let mut out = ImportedLibrary {
        app: "m3u",
        ..Default::default()
    };
    let mut name = default_name.to_string();
    let mut pending: Option<(Option<f64>, String)> = None;
    let mut index_of: HashMap<String, usize> = HashMap::new();
    let mut list = Vec::new();

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let (dur, label) = info.split_once(',').unwrap_or((info, ""));
            // Duration may carry attributes: `#EXTINF:123 tvg-id="x",Title`
            let dur = dur
                .split_whitespace()
                .next()
                .and_then(|d| d.parse::<f64>().ok());
            pending = Some((dur.filter(|d| *d > 0.0), label.trim().to_string()));
            continue;
        }
        if let Some(n) = line.strip_prefix("#PLAYLIST:") {
            if !n.trim().is_empty() {
                name = n.trim().to_string();
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.contains("://") && !line.starts_with("file:") {
            out.warnings.push(Warning::new(
                WarningKind::Skipped,
                format!("stream URL skipped: {line}"),
            ));
            pending = None;
            continue;
        }
        let raw = if line.starts_with("file:") {
            file_url_to_path(line)
        } else {
            line.to_string()
        };
        let path = resolve(base, &raw);
        let idx = *index_of.entry(path.clone()).or_insert_with(|| {
            let (duration_sec, label) = pending.take().unwrap_or((None, String::new()));
            let (artist, title) = match label.split_once(" - ") {
                Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
                None => (String::new(), label),
            };
            out.tracks.push(ImportedTrack {
                external_id: path.clone(),
                track: Track {
                    title,
                    artist,
                    duration_sec,
                    ..Track::new(path.clone())
                },
                cues: Vec::new(),
                beat_markers: Vec::new(),
            });
            out.tracks.len() - 1
        });
        pending = None;
        list.push(idx);
    }
    out.nodes
        .push(ImportedNode::list(name, NodeKind::Playlist, list));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_m3u_with_relative_and_absolute_paths() {
        let content = "\u{feff}#EXTM3U\n#PLAYLIST:Friday Set\n\
            #EXTINF:372,Artist A - Track One\n../House/Artist A - Track One.mp3\n\
            #EXTINF:400,Artist B - Tempo Change\nE:\\Music\\Techno\\B.flac\n\
            /abs/c.wav\n\
            ../House/Artist A - Track One.mp3\n\
            http://radio.example/stream\n\
            file:///home/dj/x%20y.mp3\n";
        let lib = parse(
            &decode(content.as_bytes()),
            "fallback",
            Path::new("/music/Lists"),
        );
        let paths: Vec<&str> = lib.tracks.iter().map(|t| t.track.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "/music/House/Artist A - Track One.mp3",
                "E:/Music/Techno/B.flac",
                "/abs/c.wav",
                "/home/dj/x y.mp3",
            ]
        );
        assert_eq!(lib.tracks[0].track.artist, "Artist A");
        assert_eq!(lib.tracks[0].track.title, "Track One");
        assert_eq!(lib.tracks[0].track.duration_sec, Some(372.0));
        assert_eq!(lib.tracks[2].track.title, "");
        assert_eq!(lib.nodes[0].name, "Friday Set");
        assert_eq!(lib.nodes[0].tracks, [0, 1, 2, 0, 3]);
        assert_eq!(lib.warnings.len(), 1);
    }

    #[test]
    fn latin1_fallback() {
        let bytes = b"Caf\xe9 del Mar.mp3\n";
        assert_eq!(decode(bytes), "Café del Mar.mp3\n");
        let lib = parse(&decode(bytes), "x", Path::new("/m"));
        assert_eq!(lib.tracks[0].track.path, "/m/Café del Mar.mp3");
        assert_eq!(lib.nodes[0].name, "x");
    }
}

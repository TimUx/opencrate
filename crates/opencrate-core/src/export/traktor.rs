// SPDX-License-Identifier: GPL-3.0-or-later
//! Traktor NML writer (`collection.nml` layout of Traktor Pro 4, `VERSION="20"`).
//!
//! The file is meant for Traktor's "Import Another Collection". See `docs/FORMATS.md` for the
//! attributes and which of them are still unverified.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};

use super::paths::{MAC_STARTUP_VOLUME, TargetOs, TargetPath};
use super::xml::attr;
use super::{ExportSet, ExportTrack};
use crate::beatgrid;
use crate::import::ImportedNode;
use crate::import::util::civil_from_days;
use crate::key::KeyNotation;
use crate::model::{CueKind, NodeKind};

pub const FILE_NAME: &str = "traktor.nml";

/// Directory separator inside `LOCATION DIR` and playlist keys.
const SEP: &str = "/:";

#[derive(Debug, Clone)]
pub struct TraktorOptions {
    /// Write `LOCK="1"` for tracks with BPM or beatgrid, so Traktor does not re-analyse them.
    pub analysis_lock: bool,
    /// `LOCATION VOLUMEID` (Windows: volume serial as 8 hex digits), if known.
    pub volume_id: Option<String>,
    /// Unix time written as modification/lock time.
    pub now: i64,
}

/// `(VOLUME, DIR, FILE)` of a target path.
pub fn location(t: &TargetPath) -> (String, String, String) {
    let volume = match t.os {
        TargetOs::MacOs if t.volume.is_empty() => MAC_STARTUP_VOLUME.to_string(),
        _ => t.volume.clone(),
    };
    let mut dir = String::from(SEP);
    for d in &t.dirs {
        dir.push_str(d);
        dir.push_str(SEP);
    }
    (volume, dir, t.file.clone())
}

/// Playlist entry key: `VOLUME + DIR + FILE`, e.g. `E:/:Music/:a.mp3`.
pub fn primary_key(t: &TargetPath) -> String {
    let (v, d, f) = location(t);
    format!("{v}{d}{f}")
}

pub fn write(set: &ExportSet, opts: &TraktorOptions, w: &mut dyn Write) -> io::Result<()> {
    let keys: Vec<String> = set.tracks.iter().map(|t| primary_key(&t.target)).collect();
    let mut seen = HashSet::new();
    let unique: Vec<usize> = (0..set.tracks.len())
        .filter(|&i| seen.insert(keys[i].to_lowercase()))
        .collect();

    writeln!(
        w,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no" ?>"#
    )?;
    writeln!(
        w,
        r#"<NML VERSION="20"><HEAD COMPANY="OpenCrate" PROGRAM="OpenCrate {}"></HEAD>"#,
        crate::VERSION
    )?;
    writeln!(w, "<MUSICFOLDERS></MUSICFOLDERS>")?;
    write!(w, r#"<COLLECTION ENTRIES="{}">"#, unique.len())?;
    for &i in &unique {
        write_entry(w, &set.tracks[i], opts)?;
    }
    writeln!(w, "</COLLECTION>")?;
    writeln!(w, r#"<SETS ENTRIES="0"></SETS>"#)?;
    write!(w, r#"<PLAYLISTS><NODE TYPE="FOLDER" NAME="$ROOT">"#)?;
    write_subnodes(w, &set.nodes, &keys, "")?;
    writeln!(w, "</NODE>")?;
    writeln!(w, "</PLAYLISTS>")?;
    writeln!(w, "<INDEXING></INDEXING>")?;
    writeln!(w, "</NML>")?;
    Ok(())
}

fn write_entry(w: &mut dyn Write, et: &ExportTrack, opts: &TraktorOptions) -> io::Result<()> {
    let t = &et.track;
    let (date, secs) = date_parts(opts.now);
    write!(w, r#"<ENTRY MODIFIED_DATE="{date}" MODIFIED_TIME="{secs}""#)?;
    let grid = beatgrid::non_negative(&et.beat_markers);
    if opts.analysis_lock && (t.bpm.is_some() || !grid.is_empty()) {
        write!(
            w,
            r#" LOCK="1" LOCK_MODIFICATION_TIME="{}""#,
            iso_datetime(opts.now)
        )?;
    }
    if !t.title.is_empty() {
        write!(w, r#" TITLE="{}""#, attr(&t.title))?;
    }
    if !t.artist.is_empty() {
        write!(w, r#" ARTIST="{}""#, attr(&t.artist))?;
    }
    let (volume, dir, file) = location(&et.target);
    write!(
        w,
        r#"><LOCATION DIR="{}" FILE="{}" VOLUME="{}""#,
        attr(&dir),
        attr(&file),
        attr(&volume)
    )?;
    if let Some(id) = &opts.volume_id {
        write!(w, r#" VOLUMEID="{}""#, attr(id))?;
    }
    writeln!(w, "></LOCATION>")?;

    if !t.album.is_empty() || t.track_no.is_some() {
        write!(w, "<ALBUM")?;
        if let Some(n) = t.track_no {
            write!(w, r#" TRACK="{n}""#)?;
        }
        if !t.album.is_empty() {
            write!(w, r#" TITLE="{}""#, attr(&t.album))?;
        }
        writeln!(w, "></ALBUM>")?;
    }
    writeln!(
        w,
        r#"<MODIFICATION_INFO AUTHOR_TYPE="user"></MODIFICATION_INFO>"#
    )?;

    write!(w, "<INFO")?;
    if let Some(b) = t.bitrate {
        write!(w, r#" BITRATE="{}""#, u64::from(b) * 1000)?;
    }
    if !t.genre.is_empty() {
        write!(w, r#" GENRE="{}""#, attr(&t.genre))?;
    }
    if !t.comment.is_empty() {
        write!(w, r#" COMMENT="{}""#, attr(&t.comment))?;
    }
    if let Some(k) = t.key {
        write!(w, r#" KEY="{}""#, k.format(KeyNotation::OpenKey))?;
    }
    if let Some(d) = t.duration_sec {
        write!(
            w,
            r#" PLAYTIME="{}" PLAYTIME_FLOAT="{d:.6}""#,
            d.round() as i64
        )?;
    }
    if t.rating > 0 {
        write!(w, r#" RANKING="{}""#, u32::from(t.rating.min(5)) * 51)?;
    }
    let added = if t.date_added > 0 {
        t.date_added
    } else {
        opts.now
    };
    write!(w, r#" IMPORT_DATE="{}""#, date_parts(added).0)?;
    if let Some(y) = t.year {
        write!(w, r#" RELEASE_DATE="{y}/1/1""#)?;
    }
    writeln!(w, "></INFO>")?;

    let bpm = t.bpm.or_else(|| grid.first().map(|m| m.bpm));
    if let Some(bpm) = bpm {
        writeln!(
            w,
            r#"<TEMPO BPM="{bpm:.6}" BPM_QUALITY="100.000000"></TEMPO>"#
        )?;
    }
    if let Some(k) = t.key {
        writeln!(w, r#"<MUSICAL_KEY VALUE="{}"></MUSICAL_KEY>"#, k.value())?;
    }

    for (i, m) in grid.iter().enumerate() {
        let name = if i == 0 { "AutoGrid" } else { "Beat Marker" };
        writeln!(
            w,
            r#"<CUE_V2 NAME="{name}" DISPL_ORDER="0" TYPE="4" START="{:.6}" LEN="0.000000" REPEATS="-1" HOTCUE="-1"><GRID BPM="{:.6}"></GRID>"#,
            m.position_sec * 1000.0,
            m.bpm
        )?;
        writeln!(w, "</CUE_V2>")?;
    }
    let mut cues: Vec<_> = et.cues.iter().collect();
    cues.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    for c in cues {
        let ty = match c.kind {
            CueKind::HotCue | CueKind::Memory => 0,
            CueKind::FadeIn => 1,
            CueKind::FadeOut => 2,
            CueKind::Load => 3,
            CueKind::Loop => 5,
        };
        let len = if c.kind == CueKind::Loop {
            c.length_sec
        } else {
            0.0
        };
        let hotcue = c.slot.filter(|&s| s < 8).map_or(-1, i32::from);
        let name = if c.label.is_empty() { "n.n." } else { &c.label };
        write!(
            w,
            r#"<CUE_V2 NAME="{}" DISPL_ORDER="0" TYPE="{ty}" START="{:.6}" LEN="{:.6}" REPEATS="-1" HOTCUE="{hotcue}""#,
            attr(name),
            c.start_sec * 1000.0,
            len * 1000.0
        )?;
        if let Some(rgb) = c.color {
            write!(w, r##" COLOR="#{rgb:06X}""##)?;
        }
        writeln!(w, "></CUE_V2>")?;
    }
    writeln!(w, "</ENTRY>")
}

fn write_subnodes(
    w: &mut dyn Write,
    nodes: &[ImportedNode],
    keys: &[String],
    parent_path: &str,
) -> io::Result<()> {
    write!(w, r#"<SUBNODES COUNT="{}">"#, nodes.len())?;
    for n in nodes {
        let name = if n.name.trim().is_empty() {
            "Unnamed"
        } else {
            &n.name
        };
        let path = format!("{parent_path}/{name}");
        match n.kind {
            NodeKind::Folder => {
                write!(w, r#"<NODE TYPE="FOLDER" NAME="{}">"#, attr(name))?;
                write_subnodes(w, &n.children, keys, &path)?;
                writeln!(w, "</NODE>")?;
            }
            // Traktor has no crates: they become playlists.
            NodeKind::Playlist | NodeKind::Crate => {
                write!(
                    w,
                    r#"<NODE TYPE="PLAYLIST" NAME="{}"><PLAYLIST ENTRIES="{}" TYPE="LIST" UUID="{}">"#,
                    attr(name),
                    n.tracks.len(),
                    uuid_for(&path)
                )?;
                for &t in &n.tracks {
                    writeln!(
                        w,
                        r#"<ENTRY><PRIMARYKEY TYPE="TRACK" KEY="{}"></PRIMARYKEY>"#,
                        attr(&keys[t])
                    )?;
                    writeln!(w, "</ENTRY>")?;
                }
                writeln!(w, "</PLAYLIST>")?;
                writeln!(w, "</NODE>")?;
            }
        }
    }
    writeln!(w, "</SUBNODES>")
}

/// Stable 32-hex-digit id for a playlist path, so re-exports update the same playlist.
fn uuid_for(path: &str) -> String {
    let half = |salt: &str| {
        let mut h = DefaultHasher::new();
        salt.hash(&mut h);
        path.hash(&mut h);
        h.finish()
    };
    format!("{:016x}{:016x}", half("opencrate-a"), half("opencrate-b"))
}

/// `("2024/3/1", seconds since midnight)` (UTC).
fn date_parts(unix: i64) -> (String, i64) {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    (format!("{y}/{m}/{d}"), unix.rem_euclid(86_400))
}

/// `2024-03-01T12:00:00` (UTC).
fn iso_datetime(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    let s = unix.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_and_keys() {
        let t = TargetPath::parse(TargetOs::Windows, "E:/Music/House/a.mp3").unwrap();
        assert_eq!(
            location(&t),
            ("E:".into(), "/:Music/:House/:".into(), "a.mp3".into())
        );
        assert_eq!(primary_key(&t), "E:/:Music/:House/:a.mp3");
        let m = TargetPath::parse(TargetOs::MacOs, "/Users/dj/a.mp3").unwrap();
        assert_eq!(primary_key(&m), "Macintosh HD/:Users/:dj/:a.mp3");
        let root = TargetPath::parse(TargetOs::Windows, "E:/a.mp3").unwrap();
        assert_eq!(location(&root).1, "/:");
    }

    #[test]
    fn dates() {
        assert_eq!(date_parts(1_709_294_400), ("2024/3/1".into(), 43_200));
        assert_eq!(iso_datetime(1_709_294_400), "2024-03-01T12:00:00");
        assert_eq!(uuid_for("/Gigs/Friday").len(), 32);
        assert_eq!(uuid_for("/a"), uuid_for("/a"));
        assert_ne!(uuid_for("/a"), uuid_for("/b"));
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! Mixxx importer (`mixxxdb.sqlite`, Mixxx 2.3 and newer).
//!
//! Verified against the Mixxx sources (`res/schema.xml`, `src/library/dao/cuedao.cpp`,
//! `src/track/beats.cpp`, `src/proto/beats.proto`, `src/proto/keys.proto`,
//! `src/track/cueinfo.h`, `src/library/dao/playlistdao.h`). Details: `docs/FORMATS.md`.
//!
//! The database is never opened in place: it is copied (with its WAL file) to a temporary
//! directory first, so a running Mixxx is not disturbed and nothing can be written back.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};

use super::util::{Warning, WarningKind, parse_datetime, parse_track_no, parse_year};
use super::{ImportedLibrary, ImportedNode, ImportedTrack};
use crate::key::Key;
use crate::model::{BeatMarker, Cue, CueKind, HOT_CUE_SLOTS, NodeKind, Track};
use crate::{Error, Result};

/// Oldest Mixxx schema with all columns we read (`library.color`, schema revision 31 = Mixxx 2.3).
const MIN_SCHEMA: i64 = 31;

/// `mixxx::CueType`
pub(crate) mod cue_type {
    pub const HOT_CUE: i64 = 1;
    pub const MAIN_CUE: i64 = 2;
    pub const LOOP: i64 = 4;
    pub const JUMP: i64 = 5;
    pub const INTRO: i64 = 6;
    pub const OUTRO: i64 = 7;
    pub const N60DB_SOUND: i64 = 8;
}

/// `PlaylistDAO::HiddenType::PLHT_NOT_HIDDEN` – Auto DJ (1) and set logs (2) are skipped.
const PLAYLIST_NOT_HIDDEN: i64 = 0;

/// Candidate locations of `mixxxdb.sqlite` on this OS, existing ones first.
pub fn default_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let home = dirs::home_dir();
    if cfg!(target_os = "linux") {
        if let Some(h) = &home {
            paths.push(h.join(".mixxx/mixxxdb.sqlite"));
            paths.push(h.join(".var/app/org.mixxx.Mixxx/.mixxx/mixxxdb.sqlite"));
        }
    } else if cfg!(target_os = "windows") {
        if let Some(d) = dirs::data_local_dir() {
            paths.push(d.join("Mixxx").join("mixxxdb.sqlite"));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(h) = &home {
            paths.push(h.join(
                "Library/Containers/org.mixxx.mixxx/Data/Library/Application Support/Mixxx/mixxxdb.sqlite",
            ));
            paths.push(h.join("Library/Application Support/Mixxx/mixxxdb.sqlite"));
        }
    }
    paths.sort_by_key(|p| !p.is_file());
    paths
}

/// Reads a Mixxx library. `path` is the `mixxxdb.sqlite` file.
pub fn read(path: &Path) -> Result<ImportedLibrary> {
    let tmp = tempfile::tempdir()?;
    let copy = tmp.path().join("mixxxdb.sqlite");
    std::fs::copy(path, &copy)?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", path.display()));
        if side.is_file() {
            std::fs::copy(&side, format!("{}{suffix}", copy.display()))?;
        }
    }
    let conn = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut lib = read_connection(&conn)?;
    lib.check_files();
    Ok(lib)
}

fn read_connection(conn: &Connection) -> Result<ImportedLibrary> {
    let schema: i64 = conn
        .query_row(
            "SELECT value FROM settings WHERE name = 'mixxx.schema.version'",
            [],
            |r| r.get::<_, String>(0),
        )
        .map_err(|_| Error::Invalid("not a Mixxx database (no schema version)".into()))?
        .parse()
        .map_err(|_| Error::Invalid("invalid Mixxx schema version".into()))?;
    if schema < MIN_SCHEMA {
        return Err(Error::Invalid(format!(
            "Mixxx database schema {schema} is too old – open it once with Mixxx 2.3 or newer"
        )));
    }

    let mut out = ImportedLibrary {
        app: "mixxx",
        ..Default::default()
    };
    let mut index_of: HashMap<i64, usize> = HashMap::new();
    let mut samplerates: Vec<u32> = Vec::new();

    let mut stmt = conn.prepare(
        "SELECT l.id, tl.location, l.title, l.artist, l.album, l.genre, l.comment, l.year,
                l.tracknumber, l.duration, l.bitrate, l.samplerate, tl.filesize, l.bpm, l.bpm_lock,
                l.key_id, l.rating, l.color, l.datetime_added, l.beats, l.beats_version
         FROM library l JOIN track_locations tl ON l.location = tl.id
         WHERE coalesce(l.mixxx_deleted, 0) = 0
         ORDER BY l.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let Some(path) = text(r, 1).filter(|p| !p.is_empty()) else {
            out.warnings.push(Warning::new(
                WarningKind::Skipped,
                format!("Mixxx track {id} has no file location"),
            ));
            continue;
        };
        let samplerate = int(r, 11).filter(|&s| s > 0).map(|s| s as u32);
        let bpm = real(r, 13).filter(|&b| b > 0.0 && b.is_finite());
        let track = Track {
            path,
            title: text(r, 2).unwrap_or_default(),
            artist: text(r, 3).unwrap_or_default(),
            album: text(r, 4).unwrap_or_default(),
            genre: text(r, 5).unwrap_or_default(),
            comment: text(r, 6).unwrap_or_default(),
            year: text(r, 7).as_deref().and_then(parse_year),
            track_no: text(r, 8).as_deref().and_then(parse_track_no),
            duration_sec: real(r, 9).filter(|&d| d > 0.0),
            bitrate: int(r, 10).filter(|&b| b > 0).map(|b| b as u32),
            samplerate,
            file_size: int(r, 12).filter(|&s| s > 0).map(|s| s as u64),
            bpm,
            bpm_locked: int(r, 14).unwrap_or(0) != 0,
            // ChromaticKey: 1..=12 major C..B, 13..=24 minor c..b, 0 = invalid.
            key: int(r, 15)
                .filter(|k| (1..=24).contains(k))
                .and_then(|k| Key::new((k - 1) as u8)),
            rating: int(r, 16).unwrap_or(0).clamp(0, 5) as u8,
            color: int(r, 17).map(|c| (c & 0xFF_FFFF) as u32),
            date_added: text(r, 18).as_deref().and_then(parse_datetime).unwrap_or(0),
            ..Track::default()
        };
        let beat_markers = match (samplerate, blob(r, 19), text(r, 20)) {
            (Some(sr), Some(data), Some(version)) => {
                match decode_beats(&version, &data, f64::from(sr)) {
                    Some(m) => m,
                    None => {
                        out.warnings.push(Warning::new(
                            WarningKind::InvalidValue,
                            format!("{}: unreadable beatgrid ({version})", track.path),
                        ));
                        Vec::new()
                    }
                }
            }
            _ => Vec::new(),
        };
        index_of.insert(id, out.tracks.len());
        samplerates.push(samplerate.unwrap_or(0));
        out.tracks.push(ImportedTrack {
            external_id: id.to_string(),
            track,
            cues: Vec::new(),
            beat_markers,
        });
    }
    drop(rows);

    read_cues(conn, &index_of, &samplerates, &mut out)?;

    // Playlists (only regular ones) and crates. Mixxx has no folders.
    let mut stmt =
        conn.prepare("SELECT id, name FROM Playlists WHERE hidden = ?1 ORDER BY position, id")?;
    let playlists: Vec<(i64, String)> = stmt
        .query_map([PLAYLIST_NOT_HIDDEN], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, name) in playlists {
        let tracks = member_tracks(
            conn,
            "SELECT track_id FROM PlaylistTracks WHERE playlist_id = ?1 ORDER BY position",
            id,
            &index_of,
        )?;
        out.nodes
            .push(ImportedNode::list(name, NodeKind::Playlist, tracks));
    }
    let mut stmt = conn.prepare("SELECT id, name FROM crates ORDER BY name COLLATE NOCASE")?;
    let crates: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, name) in crates {
        let tracks = member_tracks(
            conn,
            "SELECT track_id FROM crate_tracks WHERE crate_id = ?1 ORDER BY track_id",
            id,
            &index_of,
        )?;
        out.nodes
            .push(ImportedNode::list(name, NodeKind::Crate, tracks));
    }
    Ok(out)
}

fn member_tracks(
    conn: &Connection,
    sql: &str,
    id: i64,
    index_of: &HashMap<i64, usize>,
) -> Result<Vec<usize>> {
    let mut stmt = conn.prepare(sql)?;
    let ids = stmt.query_map([id], |r| r.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for tid in ids {
        // Deleted tracks can still be referenced; skip them.
        if let Some(&i) = index_of.get(&tid?) {
            out.push(i);
        }
    }
    Ok(out)
}

fn read_cues(
    conn: &Connection,
    index_of: &HashMap<i64, usize>,
    samplerates: &[u32],
    out: &mut ImportedLibrary,
) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT track_id, type, position, length, hotcue, label, color FROM cues
         ORDER BY track_id, position",
    )?;
    let mut rows = stmt.query([])?;
    let mut used_slots: HashMap<usize, HashSet<u8>> = HashMap::new();
    while let Some(r) = rows.next()? {
        let Some(&idx) = index_of.get(&r.get::<_, i64>(0)?) else {
            continue;
        };
        let sr = samplerates[idx];
        let kind = int(r, 1).unwrap_or(0);
        let position = real(r, 2).unwrap_or(-1.0);
        let path = &out.tracks[idx].track.path;
        if sr == 0 {
            out.warnings.push(Warning::new(
                WarningKind::Skipped,
                format!("{path}: cues skipped, unknown sample rate"),
            ));
            continue;
        }
        if position < 0.0 {
            continue; // Mixxx uses -1 for "not set"
        }
        // Stored as engine samples (stereo-interleaved): seconds = value / (rate * 2).
        let to_sec = |v: f64| v / (f64::from(sr) * 2.0);
        let start_sec = to_sec(position);
        let length_sec = to_sec(real(r, 3).unwrap_or(0.0).max(0.0));
        let hotcue = int(r, 4).unwrap_or(-1);
        let label = text(r, 5).unwrap_or_default();
        let color = int(r, 6).map(|c| (c & 0xFF_FFFF) as u32);

        let slots = used_slots.entry(idx).or_default();
        let mut slot = u8::try_from(hotcue)
            .ok()
            .filter(|s| *s < HOT_CUE_SLOTS && !slots.contains(s));
        if hotcue >= i64::from(HOT_CUE_SLOTS) {
            out.warnings.push(Warning::new(
                WarningKind::UnsupportedCue,
                format!(
                    "{path}: hot cue {} kept as memory cue (only 8 pads)",
                    hotcue + 1
                ),
            ));
        }
        let kind = match kind {
            cue_type::HOT_CUE | cue_type::JUMP => {
                if slot.is_some() {
                    CueKind::HotCue
                } else {
                    CueKind::Memory
                }
            }
            cue_type::LOOP if length_sec > 0.0 => CueKind::Loop,
            cue_type::MAIN_CUE => {
                slot = None;
                CueKind::Load
            }
            cue_type::INTRO => {
                slot = None;
                CueKind::FadeIn
            }
            cue_type::OUTRO => {
                slot = None;
                CueKind::FadeOut
            }
            cue_type::N60DB_SOUND => continue, // internal, not shown to users
            other => {
                out.warnings.push(Warning::new(
                    WarningKind::UnsupportedCue,
                    format!("{path}: Mixxx cue type {other} skipped"),
                ));
                continue;
            }
        };
        if let Some(s) = slot {
            slots.insert(s);
        }
        out.tracks[idx].cues.push(Cue {
            id: 0,
            track_id: 0,
            kind,
            slot,
            start_sec,
            length_sec: if matches!(kind, CueKind::HotCue | CueKind::Memory | CueKind::Load) {
                0.0
            } else {
                length_sec
            },
            label,
            color,
        });
    }
    Ok(())
}

// ---- column helpers (Mixxx columns are loosely typed) -----------------------------------------

fn text(r: &Row<'_>, i: usize) -> Option<String> {
    match r.get_ref(i).ok()? {
        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        _ => None,
    }
}

fn int(r: &Row<'_>, i: usize) -> Option<i64> {
    match r.get_ref(i).ok()? {
        ValueRef::Integer(n) => Some(n),
        ValueRef::Real(f) => Some(f as i64),
        ValueRef::Text(t) => std::str::from_utf8(t).ok()?.trim().parse().ok(),
        _ => None,
    }
}

fn real(r: &Row<'_>, i: usize) -> Option<f64> {
    match r.get_ref(i).ok()? {
        ValueRef::Integer(n) => Some(n as f64),
        ValueRef::Real(f) => Some(f),
        ValueRef::Text(t) => std::str::from_utf8(t).ok()?.trim().parse().ok(),
        _ => None,
    }
}

fn blob(r: &Row<'_>, i: usize) -> Option<Vec<u8>> {
    match r.get_ref(i).ok()? {
        ValueRef::Blob(b) if !b.is_empty() => Some(b.to_vec()),
        _ => None,
    }
}

// ---- beatgrid -------------------------------------------------------------------------------

/// Decodes `library.beats`. Positions in the protobuf are frames (samples per channel).
fn decode_beats(version: &str, data: &[u8], samplerate: f64) -> Option<Vec<BeatMarker>> {
    match version {
        "BeatGrid-2.0" => {
            let (bpm, frame) = proto::beat_grid(data)?;
            (bpm > 0.0 && bpm.is_finite())
                .then(|| vec![BeatMarker::new(frame as f64 / samplerate, bpm)])
        }
        "BeatMap-1.0" => {
            let times: Vec<f64> = proto::beat_map(data)?
                .into_iter()
                .map(|f| f as f64 / samplerate)
                .collect();
            let markers = crate::beatgrid::markers_from_beats(&times);
            (!markers.is_empty()).then_some(markers)
        }
        _ => None,
    }
}

/// Minimal protobuf reader for `mixxx.track.io.BeatGrid` / `BeatMap` (see `src/proto/beats.proto`).
pub(crate) mod proto {
    struct Reader<'a> {
        buf: &'a [u8],
        pos: usize,
    }

    impl<'a> Reader<'a> {
        fn new(buf: &'a [u8]) -> Self {
            Self { buf, pos: 0 }
        }

        fn done(&self) -> bool {
            self.pos >= self.buf.len()
        }

        fn varint(&mut self) -> Option<u64> {
            let mut v = 0u64;
            for shift in (0..64).step_by(7) {
                let b = *self.buf.get(self.pos)?;
                self.pos += 1;
                v |= u64::from(b & 0x7f) << shift;
                if b & 0x80 == 0 {
                    return Some(v);
                }
            }
            None
        }

        fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
            let s = self.buf.get(self.pos..self.pos.checked_add(n)?)?;
            self.pos += n;
            Some(s)
        }

        /// Next field as (number, wire type).
        fn key(&mut self) -> Option<(u64, u8)> {
            let k = self.varint()?;
            Some((k >> 3, (k & 7) as u8))
        }

        fn double(&mut self) -> Option<f64> {
            Some(f64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
        }

        fn sub(&mut self) -> Option<Reader<'a>> {
            let n = usize::try_from(self.varint()?).ok()?;
            Some(Reader::new(self.bytes(n)?))
        }

        fn skip(&mut self, wire: u8) -> Option<()> {
            match wire {
                0 => {
                    self.varint()?;
                }
                1 => {
                    self.bytes(8)?;
                }
                2 => {
                    let n = usize::try_from(self.varint()?).ok()?;
                    self.bytes(n)?;
                }
                5 => {
                    self.bytes(4)?;
                }
                _ => return None,
            }
            Some(())
        }
    }

    /// `Beat.frame_position` (field 1, int32).
    fn beat_frame(mut r: Reader<'_>) -> Option<Option<i64>> {
        let mut frame = None;
        while !r.done() {
            match r.key()? {
                (1, 0) => frame = Some(i64::from(r.varint()? as i32)),
                (_, w) => r.skip(w)?,
            }
        }
        Some(frame)
    }

    /// `BeatGrid { Bpm bpm = 1 { double bpm = 1 }; Beat first_beat = 2 }` -> (bpm, first frame)
    pub fn beat_grid(data: &[u8]) -> Option<(f64, i64)> {
        let mut r = Reader::new(data);
        let (mut bpm, mut frame) = (None, 0);
        while !r.done() {
            match r.key()? {
                (1, 2) => {
                    let mut b = r.sub()?;
                    while !b.done() {
                        match b.key()? {
                            (1, 1) => bpm = Some(b.double()?),
                            (_, w) => b.skip(w)?,
                        }
                    }
                }
                (2, 2) => frame = beat_frame(r.sub()?)?.unwrap_or(0),
                (_, w) => r.skip(w)?,
            }
        }
        Some((bpm?, frame))
    }

    /// `BeatMap { repeated Beat beat = 1 }` -> frames
    pub fn beat_map(data: &[u8]) -> Option<Vec<i64>> {
        let mut r = Reader::new(data);
        let mut frames = Vec::new();
        while !r.done() {
            match r.key()? {
                (1, 2) => frames.extend(beat_frame(r.sub()?)?),
                (_, w) => r.skip(w)?,
            }
        }
        Some(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                break;
            }
            out.push(b | 0x80);
        }
    }

    fn beat(frame: i32) -> Vec<u8> {
        let mut b = vec![0x08];
        varint(frame as i64 as u64, &mut b);
        b
    }

    fn grid(bpm: f64, frame: i32) -> Vec<u8> {
        let mut bpm_msg = vec![0x09];
        bpm_msg.extend(bpm.to_le_bytes());
        let beat = beat(frame);
        let mut out = vec![0x0a, bpm_msg.len() as u8];
        out.extend(bpm_msg);
        out.extend([0x12, beat.len() as u8]);
        out.extend(beat);
        out
    }

    #[test]
    fn decodes_beat_grid() {
        assert_eq!(proto::beat_grid(&grid(124.0, 4410)), Some((124.0, 4410)));
        assert_eq!(proto::beat_grid(&grid(128.5, -100)), Some((128.5, -100)));
        let m = decode_beats("BeatGrid-2.0", &grid(124.0, 4410), 44100.0).unwrap();
        assert_eq!(m, vec![BeatMarker::new(0.1, 124.0)]);
        assert!(proto::beat_grid(&[0x0a, 0x20]).is_none(), "truncated");
    }

    #[test]
    fn decodes_beat_map() {
        let mut data = Vec::new();
        for f in [0, 22050, 44100, 66150] {
            let b = beat(f);
            data.push(0x0a);
            data.push(b.len() as u8);
            data.extend(b);
        }
        assert_eq!(proto::beat_map(&data), Some(vec![0, 22050, 44100, 66150]));
        let m = decode_beats("BeatMap-1.0", &data, 44100.0).unwrap();
        assert_eq!(m.len(), 1);
        assert!((m[0].bpm - 120.0).abs() < 1e-9);
        assert!(decode_beats("Unknown-9", &data, 44100.0).is_none());
    }
}

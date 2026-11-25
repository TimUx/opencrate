// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes a new Mixxx library database (`mixxxdb.sqlite`, schema revision 39 = Mixxx 2.4/2.5).
//!
//! The file is meant as a separate Mixxx profile (`mixxx --settingsPath <folder>`), so it never
//! replaces anyone's existing library. Older Mixxx versions open it (`min_compatible` 3), newer
//! ones migrate it. Conversions are the inverse of `import/mixxx.rs`; see `docs/FORMATS.md`.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, params};

use super::{ExportSet, ExportTrack};
use crate::analysis::decode;
use crate::beatgrid;
use crate::import::mixxx::cue_type;
use crate::import::util::civil_from_days;
use crate::import::{ImportedNode, Warning, WarningKind};
use crate::key::KeyNotation;
use crate::model::{BeatMarker, CueKind, NodeKind};
use crate::{Error, Result};

pub const DIR_NAME: &str = "Mixxx";
pub const FILE_NAME: &str = "mixxxdb.sqlite";
pub const SCHEMA_VERSION: u32 = 39;
const SCHEMA: &str = include_str!("mixxx_schema.sql");

/// Default colours of Mixxx's hot cue palette for pads without colour.
const PAD_COLORS: [u32; 8] = [
    0xC50A08, 0x32BE44, 0x0044FF, 0xF8D200, 0x42D4F4, 0xAF00CC, 0xFCA6D7, 0xF2F2FF,
];

#[derive(Debug, Clone)]
pub struct MixxxOptions {
    pub now: i64,
    /// Music folder on the target computer, registered as library directory (copied files).
    pub music_dir: Option<String>,
}

/// `YYYY-MM-DD HH:MM:SS` (UTC), as Mixxx stores dates.
fn datetime(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    let s = unix.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

// ---- protobuf (mixxx.track.io.BeatGrid / BeatMap, src/proto/beats.proto) --------------------

fn varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn len_field(field: u64, payload: &[u8], out: &mut Vec<u8>) {
    varint(field << 3 | 2, out);
    varint(payload.len() as u64, out);
    out.extend_from_slice(payload);
}

/// `Beat { int32 frame_position = 1; }`
fn beat(frame: i64) -> Vec<u8> {
    let mut b = Vec::new();
    varint(1 << 3, &mut b);
    varint(frame as i32 as i64 as u64, &mut b); // int32: negative values are sign-extended
    b
}

/// `BeatGrid { Bpm bpm = 1 { double bpm = 1 }; Beat first_beat = 2 }`
pub(crate) fn beat_grid(bpm: f64, first_frame: i64) -> Vec<u8> {
    let mut bpm_msg = Vec::new();
    varint(1 << 3 | 1, &mut bpm_msg);
    bpm_msg.extend_from_slice(&bpm.to_le_bytes());
    let mut out = Vec::new();
    len_field(1, &bpm_msg, &mut out);
    len_field(2, &beat(first_frame), &mut out);
    out
}

/// `BeatMap { repeated Beat beat = 1 }`
pub(crate) fn beat_map(frames: &[i64]) -> Vec<u8> {
    let mut out = Vec::new();
    for &f in frames {
        len_field(1, &beat(f), &mut out);
    }
    out
}

/// `(version, blob)` for the `beats` column.
fn encode_beats(
    markers: &[BeatMarker],
    rate: f64,
    duration: Option<f64>,
) -> Option<(&'static str, Vec<u8>)> {
    let markers = beatgrid::non_negative(markers);
    match markers.as_slice() {
        [] => None,
        [m] => Some((
            "BeatGrid-2.0",
            beat_grid(m.bpm, (m.position_sec * rate).round() as i64),
        )),
        _ => {
            let until = duration?;
            let frames: Vec<i64> = beatgrid::beat_times(&markers, until)
                .into_iter()
                .map(|t| (t * rate).round() as i64)
                .collect();
            Some(("BeatMap-1.0", beat_map(&frames)))
        }
    }
}

/// Sample rate, channels and duration of a track: from the library, else from the file header.
fn audio_props(et: &ExportTrack) -> Option<(u32, usize, Option<f64>)> {
    let t = &et.track;
    if let Some(rate) = t.samplerate.filter(|r| *r > 0) {
        return Some((rate, 2, t.duration_sec));
    }
    let p = decode::probe(Path::new(&t.path)).ok()?;
    Some((p.sample_rate, p.channels, t.duration_sec.or(p.duration_sec)))
}

/// File modification time in ms (marks the tags as synchronised, so Mixxx does not re-import them).
fn mtime_ms(path: &str) -> Option<i64> {
    let m = std::fs::metadata(path).ok()?.modified().ok()?;
    m.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

/// Creates the database at `path` (which must not exist yet or be an empty file).
pub fn write(set: &ExportSet, opts: &MixxxOptions, path: &Path) -> Result<Vec<Warning>> {
    let mut warnings = Vec::new();
    let mut conn = Connection::open(path)?;
    // Mixxx runs without foreign key enforcement, and its schema references tables that no
    // longer exist (`library_old`); rusqlite's bundled SQLite enables enforcement by default.
    conn.pragma_update(None, "foreign_keys", false)?;
    conn.execute_batch(SCHEMA)?;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO settings (name, value) VALUES ('mixxx.schema.version', ?1)",
        [SCHEMA_VERSION.to_string()],
    )?;
    if let Some(dir) = &opts.music_dir {
        tx.execute("INSERT INTO directories (directory) VALUES (?1)", [dir])?;
    }

    // Tracks (deduplicated by target path; Mixxx's location is unique).
    let mut ids: Vec<i64> = Vec::with_capacity(set.tracks.len());
    let mut by_location: HashMap<String, i64> = HashMap::new();
    for et in &set.tracks {
        let location = et.target.slashed();
        if let Some(&id) = by_location.get(&location.to_lowercase()) {
            ids.push(id);
            continue;
        }
        let id = insert_track(&tx, et, &location, opts, &mut warnings)?;
        by_location.insert(location.to_lowercase(), id);
        ids.push(id);
    }

    // Playlists and crates; Mixxx has no folders, so nested names are joined with " / ".
    let mut lists = Vec::new();
    flatten(&set.nodes, "", &mut lists);
    let now = datetime(opts.now);
    let mut crate_names: HashMap<String, usize> = HashMap::new();
    let mut playlist_pos = 0;
    for (name, node) in lists {
        let tracks: Vec<i64> = node.tracks.iter().map(|&i| ids[i]).collect();
        if node.kind == NodeKind::Crate {
            // Crate names are unique in Mixxx.
            let n = crate_names.entry(name.to_lowercase()).or_insert(0);
            *n += 1;
            let name = if *n > 1 {
                format!("{name} ({n})")
            } else {
                name
            };
            let mut unique = tracks.clone();
            unique.sort_unstable();
            unique.dedup();
            tx.execute(
                "INSERT INTO crates (name, count, show, locked, autodj_source) VALUES (?1, ?2, 1, 0, 0)",
                params![name, unique.len() as i64],
            )?;
            let crate_id = tx.last_insert_rowid();
            for t in unique {
                tx.execute(
                    "INSERT INTO crate_tracks (crate_id, track_id) VALUES (?1, ?2)",
                    params![crate_id, t],
                )?;
            }
        } else {
            playlist_pos += 1;
            tx.execute(
                "INSERT INTO Playlists (name, position, hidden, date_created, date_modified, locked)
                 VALUES (?1, ?2, 0, ?3, ?3, 0)",
                params![name, playlist_pos, now],
            )?;
            let pl = tx.last_insert_rowid();
            for (pos, t) in tracks.iter().enumerate() {
                tx.execute(
                    "INSERT INTO PlaylistTracks (playlist_id, track_id, position, pl_datetime_added)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![pl, t, pos as i64 + 1, now],
                )?;
            }
        }
    }
    tx.commit()?;
    conn.close().map_err(|(_, e)| Error::Sqlite(e))?;
    Ok(warnings)
}

fn flatten<'a>(nodes: &'a [ImportedNode], prefix: &str, out: &mut Vec<(String, &'a ImportedNode)>) {
    for n in nodes {
        let name = if n.name.trim().is_empty() {
            "Unnamed"
        } else {
            n.name.as_str()
        };
        let full = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix} / {name}")
        };
        if n.kind == NodeKind::Folder {
            flatten(&n.children, &full, out);
        } else {
            out.push((full, n));
        }
    }
}

fn insert_track(
    tx: &rusqlite::Transaction<'_>,
    et: &ExportTrack,
    location: &str,
    opts: &MixxxOptions,
    warnings: &mut Vec<Warning>,
) -> Result<i64> {
    let t = &et.track;
    let (directory, filename) = match location.rsplit_once('/') {
        Some((d, f)) => (d.to_string(), f.to_string()),
        None => (String::new(), location.to_string()),
    };
    tx.execute(
        "INSERT INTO track_locations (location, filename, directory, filesize, fs_deleted, needs_verification)
         VALUES (?1, ?2, ?3, ?4, 0, 0)",
        params![location, filename, directory, t.file_size.map(|s| s as i64)],
    )?;
    let location_id = tx.last_insert_rowid();

    let props = audio_props(et);
    if props.is_none() && (!et.cues.is_empty() || !et.beat_markers.is_empty()) {
        warnings.push(Warning::new(
            WarningKind::InvalidValue,
            format!(
                "{}: sample rate unknown – cues and beatgrid not exported",
                t.path
            ),
        ));
    }
    let (rate, channels, duration) =
        props
            .map(|(r, c, d)| (Some(r), c, d))
            .unwrap_or((None, 2, t.duration_sec));

    let beats = rate.and_then(|r| encode_beats(&et.beat_markers, f64::from(r), duration));
    if et.beat_markers.len() > 1 && duration.is_none() {
        warnings.push(Warning::new(
            WarningKind::InvalidValue,
            format!(
                "{}: tempo changes need the track length – beatgrid not exported",
                t.path
            ),
        ));
    }
    let bpm = t.bpm.or_else(|| et.beat_markers.first().map(|m| m.bpm));
    let ext = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let filetype = if ext == "aif" {
        "aiff".to_string()
    } else {
        ext
    };
    // Main cue in the legacy `cuepoint` column too (engine samples).
    let main_cue = et
        .cues
        .iter()
        .find(|c| c.kind == CueKind::Load)
        .zip(rate)
        .map(|(c, r)| (c.start_sec * f64::from(r) * 2.0).round() as i64);

    tx.execute(
        "INSERT INTO library (
            artist, title, album, year, genre, tracknumber, location, comment, duration, bitrate,
            samplerate, cuepoint, bpm, channels, datetime_added, mixxx_deleted, played,
            header_parsed, filetype, timesplayed, rating, key, key_id, beats, beats_version,
            beats_sub_version, bpm_lock, color, source_synchronized_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 0, 0,
                 1, ?16, 0, ?17, ?18, ?19, ?20, ?21, '', ?22, ?23, ?24)",
        params![
            t.artist,
            t.title,
            t.album,
            t.year.map(|y| y.to_string()).unwrap_or_default(),
            t.genre,
            t.track_no.map(|n| n.to_string()).unwrap_or_default(),
            location_id,
            t.comment,
            duration,
            t.bitrate,
            rate,
            main_cue,
            bpm,
            channels as i64,
            datetime(if t.date_added > 0 {
                t.date_added
            } else {
                opts.now
            }),
            filetype,
            i64::from(t.rating.min(5)),
            t.key
                .map(|k| k.format(KeyNotation::Classic))
                .unwrap_or_default(),
            t.key.map_or(0, |k| i64::from(k.value()) + 1),
            beats.as_ref().map(|b| b.1.clone()),
            beats.as_ref().map(|b| b.0),
            i64::from(t.bpm_locked || beats.is_some()),
            t.color.map(i64::from),
            mtime_ms(&t.path),
        ],
    )?;
    let track_id = tx.last_insert_rowid();

    let Some(rate) = rate else {
        return Ok(track_id);
    };
    let samples = |sec: f64| sec * f64::from(rate) * 2.0;
    // Pads 0–7 as in OpenCrate; memory cues and loops without pad go to pads 9+ (Mixxx has 36).
    let mut used: Vec<i64> = et
        .cues
        .iter()
        .filter_map(|c| c.slot.map(i64::from))
        .collect();
    let mut next_free = || {
        let mut p = 8;
        while used.contains(&p) {
            p += 1;
        }
        used.push(p);
        p
    };
    let mut sorted: Vec<_> = et.cues.iter().collect();
    sorted.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    for c in sorted {
        let (ty, hotcue, length) = match c.kind {
            CueKind::HotCue => (
                cue_type::HOT_CUE,
                c.slot.map_or_else(&mut next_free, i64::from),
                0.0,
            ),
            CueKind::Memory => (cue_type::HOT_CUE, next_free(), 0.0),
            CueKind::Loop => (
                cue_type::LOOP,
                c.slot.map_or_else(&mut next_free, i64::from),
                c.length_sec,
            ),
            CueKind::Load => (cue_type::MAIN_CUE, -1, 0.0),
            CueKind::FadeIn => (cue_type::INTRO, -1, c.length_sec),
            CueKind::FadeOut => (cue_type::OUTRO, -1, c.length_sec),
        };
        let color = c
            .color
            .or_else(|| (hotcue >= 0).then(|| PAD_COLORS[(hotcue % 8) as usize]))
            .unwrap_or(0);
        tx.execute(
            "INSERT INTO cues (track_id, type, position, length, hotcue, label, color)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                track_id,
                ty,
                samples(c.start_sec),
                samples(length),
                hotcue,
                c.label,
                i64::from(color)
            ],
        )?;
    }
    Ok(track_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protobuf_round_trip_with_the_importer() {
        let g = beat_grid(124.0, 4410);
        assert_eq!(
            crate::import::mixxx::proto::beat_grid(&g),
            Some((124.0, 4410))
        );
        let m = beat_map(&[0, 22_050, 44_100]);
        assert_eq!(
            crate::import::mixxx::proto::beat_map(&m),
            Some(vec![0, 22_050, 44_100])
        );
    }

    #[test]
    fn dates() {
        assert_eq!(datetime(1_709_209_815), "2024-02-29 12:30:15");
    }
}

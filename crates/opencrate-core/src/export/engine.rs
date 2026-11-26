// SPDX-License-Identifier: GPL-3.0-or-later
//! Engine DJ export (Denon DJ / Numark / Rane players and Engine DJ Desktop): a new
//! `Engine Library/Database2/m.db` on the drive, schema 3.0.2 (Engine DJ 4.5 and 5.x).
//!
//! Format from libdjinterop (github.com/xsco/libdjinterop, LGPL-3.0-or-later): the schema in
//! `engine_schema.sql` is generated from it (`scripts/engine_schema.py`) and matches the empty
//! databases of Engine DJ Desktop 5.0.0 and SC5000 firmware 5.0.1 in its test data. The
//! performance data blobs follow its `v2/*_blob.cpp` encoders (shared by schema 3):
//! zlib-compressed (`u32 BE length` + zlib stream) except `loops`, mostly big-endian, but beat
//! grid markers and loops are little-endian. Positions are in samples of the track.
//!
//! Track paths are relative to the `Engine Library` folder (`../Music/Artist/track.mp3`).
//! An `Engine Library` folder that OpenCrate did not create is never touched.

use std::collections::HashSet;
use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::path::Path;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use rusqlite::{Connection, params};

use super::{ExportSet, ExportTrack, pads};
use crate::analysis::{self, decode};
use crate::beatgrid;
use crate::db::Library;
use crate::import::util::civil_from_days;
use crate::import::{ImportedNode, Warning, WarningKind};
use crate::key::Key;
use crate::model::{BeatMarker, Cue, CueKind, NodeKind, Waveform};
use crate::{Error, Result};

pub const LIBRARY_DIR: &str = "Engine Library";
pub const DATABASE: &str = "Engine Library/Database2/m.db";
pub const MARKER: &str = "Engine Library/OPENCRATE.txt";

/// An Engine DJ "Database2" schema and the Engine versions that use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineSchema {
    pub version: &'static str,
    pub engine: &'static str,
    sql: &'static str,
}

macro_rules! schema {
    ($v:literal, $engine:literal) => {
        EngineSchema {
            version: $v,
            engine: $engine,
            sql: include_str!(concat!("engine_schema/", $v, ".sql")),
        }
    };
}

/// All supported schemas, oldest first (generated from libdjinterop, see `engine_schema/`).
pub const SCHEMAS: [EngineSchema; 10] = [
    schema!("2.18.0", "Engine DJ 2.0 – 2.1"),
    schema!("2.20.1", "Engine DJ 2.2 – 2.3"),
    schema!("2.20.2", "Engine DJ 2.4"),
    schema!("2.20.3", "Engine DJ 3.0"),
    schema!("2.21.0", "Engine DJ 3.1 – 3.4"),
    schema!("2.21.1", "Engine DJ 4.0.0"),
    schema!("2.21.2", "Engine DJ 4.0.1"),
    schema!("3.0.0", "Engine DJ 4.1 – 4.2"),
    schema!("3.0.1", "Engine DJ 4.3"),
    schema!("3.0.2", "Engine DJ 4.5 / 5.x"),
];
pub const DEFAULT_SCHEMA: &str = "3.0.2";

/// Looks up a schema by version (`3.0.2`), default when `None`.
pub fn schema(version: Option<&str>) -> Result<&'static EngineSchema> {
    let v = version.unwrap_or(DEFAULT_SCHEMA).trim();
    SCHEMAS.iter().find(|s| s.version == v).ok_or_else(|| {
        let known: Vec<&str> = SCHEMAS.iter().map(|s| s.version).collect();
        Error::Invalid(format!(
            "unknown Engine database schema {v} (known: {})",
            known.join(", ")
        ))
    })
}

impl EngineSchema {
    fn numbers(&self) -> [i64; 3] {
        let mut n = self.version.split('.').map(|x| x.parse().unwrap_or(0));
        [
            n.next().unwrap_or(0),
            n.next().unwrap_or(0),
            n.next().unwrap_or(0),
        ]
    }
}

/// Overview waveform: always 1024 points.
const OVERVIEW_SIZE: usize = 1024;
const EMPTY_POSITION: f64 = -1.0;
/// Pad colours used when a cue has none (red, orange, yellow, green, cyan, blue, purple, pink).
const PAD_COLORS: [u32; 8] = [
    0xE81414, 0xF8821A, 0xF2D21B, 0x1FAD26, 0x10B1D2, 0x2B5AE8, 0x8C3CDC, 0xE63CA0,
];

/// Refuses to touch an Engine library on the drive that OpenCrate did not create.
pub fn check_target(root: &Path) -> Result<()> {
    if root.join(LIBRARY_DIR).exists() && !root.join(MARKER).exists() {
        return Err(Error::Invalid(format!(
            "{} already contains an Engine library (Engine Library) that was not written by \
             OpenCrate – use another drive or move the Engine Library folder away yourself",
            root.display()
        )));
    }
    Ok(())
}

pub struct EngineOptions {
    /// Lock the beat grid of tracks that have one.
    pub grid_lock: bool,
    pub schema: &'static EngineSchema,
    pub now: i64,
}

/// Writes `Engine Library/Database2/m.db` below the drive root `root`. Waveforms come from the
/// library; tracks without one are analysed on the fly (if readable).
pub fn write(
    set: &ExportSet,
    lib: Option<&Library>,
    root: &Path,
    opts: &EngineOptions,
) -> Result<Vec<Warning>> {
    check_target(root)?;
    let db_dir = root.join(LIBRARY_DIR).join("Database2");
    if root.join(MARKER).exists() && db_dir.exists() {
        // OpenCrate's own earlier export; the player may have added history databases that
        // refer to its track ids, so the whole folder is replaced.
        fs::remove_dir_all(&db_dir)?;
    }
    fs::create_dir_all(&db_dir)?;
    let mut warnings = Vec::new();

    let tmp = tempfile::NamedTempFile::new_in(&db_dir)?;
    {
        let mut conn = Connection::open(tmp.path())?;
        conn.execute_batch(opts.schema.sql)?;
        let uuid = uuid_v4();
        let [major, minor, patch] = opts.schema.numbers();
        conn.execute(
            "INSERT INTO Information (uuid, schemaVersionMajor, schemaVersionMinor, \
             schemaVersionPatch, currentPlayedIndiciator, lastRekordBoxLibraryImportReadCounter) \
             VALUES (?, ?, ?, ?, ?, NULL)",
            params![uuid, major, minor, patch, random_u64() as i64],
        )?;
        // libdjinterop's "no album art" row, referenced by albumArtId = 1.
        conn.execute("INSERT INTO AlbumArt VALUES (1, '', NULL)", [])?;

        let tx = conn.transaction()?;
        let layout = Layout::read(&tx)?;
        let mut ids = Vec::with_capacity(set.tracks.len());
        for et in &set.tracks {
            ids.push(add_track(
                &tx,
                &layout,
                et,
                lib,
                &uuid,
                opts,
                &mut warnings,
            )?);
        }
        let mut stamp = opts.now;
        add_nodes(&tx, &set.nodes, 0, &ids, &uuid, &mut stamp, &mut warnings)?;
        tx.commit()?;
    }
    tmp.persist(db_dir.join("m.db"))
        .map_err(|e| Error::Io(e.error))?;
    fs::write(
        root.join(MARKER),
        format!(
            "Written by OpenCrate {} – OpenCrate may replace this Engine library.\n",
            crate::VERSION
        ),
    )?;
    Ok(warnings)
}

/// Path relative to the `Engine Library` folder.
fn library_path(et: &ExportTrack) -> String {
    format!("../{}", et.target.slashed().trim_start_matches('/'))
}

/// Engine's key numbering walks the circle of fifths: C, Am, G, Em, D, Bm, …
pub(crate) fn engine_key(k: Key) -> i64 {
    let major = if k.is_minor() {
        (k.pitch_class() + 3) % 12
    } else {
        k.pitch_class()
    };
    let fifths = i64::from(major) * 7 % 12;
    2 * fifths + i64::from(k.is_minor())
}

fn timestamp_text(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    let s = unix.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// Which columns this schema's `Track` table has, and whether the performance data lives in a
/// separate `PerformanceData` table (schema 3) or in `Track` itself (schema 2).
struct Layout {
    track_columns: HashSet<String>,
    performance_table: bool,
}

impl Layout {
    fn read(tx: &rusqlite::Transaction<'_>) -> Result<Self> {
        let mut stmt = tx.prepare("SELECT name FROM pragma_table_info('Track')")?;
        let track_columns = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;
        let performance_table = tx.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'PerformanceData'",
            [],
            |r| r.get::<_, i64>(0),
        )? > 0;
        Ok(Self {
            track_columns,
            performance_table,
        })
    }
}

fn add_track(
    tx: &rusqlite::Transaction<'_>,
    layout: &Layout,
    et: &ExportTrack,
    lib: Option<&Library>,
    uuid: &str,
    opts: &EngineOptions,
    warnings: &mut Vec<Warning>,
) -> Result<i64> {
    use rusqlite::types::Value;
    let t = &et.track;
    let local = Path::new(&t.path);
    let probe = decode::probe(local).ok();
    let duration = t
        .duration_sec
        .or(probe.and_then(|p| p.duration_sec))
        .unwrap_or(0.0);
    let rate = f64::from(
        t.samplerate
            .or(probe.map(|p| p.sample_rate))
            .unwrap_or(44_100),
    );
    let samples = (duration * rate).round().max(0.0) as i64;
    let file_size = t
        .file_size
        .or_else(|| fs::metadata(local).ok().map(|m| m.len()));
    let filename = et.target.file.clone();
    let file_type = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let bpm = t.bpm.or(et.beat_markers.first().map(|m| m.bpm));
    let title = if t.title.is_empty() {
        t.file_name().to_string()
    } else {
        t.title.clone()
    };
    let text = |s: &str| {
        if s.is_empty() {
            Value::Null
        } else {
            Value::Text(s.to_string())
        }
    };
    let int = |v: Option<i64>| v.map_or(Value::Null, Value::Integer);
    let added = if t.date_added > 0 {
        t.date_added
    } else {
        opts.now
    };
    let created = t.file_mtime.unwrap_or(added);
    let locked = (opts.grid_lock || t.bpm_locked) && !et.beat_markers.is_empty();

    let waveform = waveform_for(et, lib, warnings);
    if et.beat_markers.is_empty() {
        warnings.push(Warning::new(
            WarningKind::InvalidValue,
            format!("{}: no beatgrid – analyse the track first", t.path),
        ));
    }
    for d in pads::dropped(&et.cues, "Engine DJ") {
        warnings.push(Warning::new(
            WarningKind::UnsupportedCue,
            format!("{}: {d}", t.path),
        ));
    }
    let key = t.key.map_or(0, engine_key) as i32;
    let performance: Vec<(&str, Value)> = vec![
        ("trackData", Value::Blob(track_data(rate, samples, key))),
        (
            "overviewWaveFormData",
            Value::Blob(overview(waveform.as_ref(), samples, rate)),
        ),
        (
            "beatData",
            Value::Blob(beat_data(&et.beat_markers, rate, samples)),
        ),
        ("quickCues", Value::Blob(quick_cues(&et.cues, rate))),
        ("loops", Value::Blob(loops(&et.cues, rate))),
        ("activeOnLoadLoops", Value::Integer(0)),
    ];

    // Columns as libdjinterop writes them; those a schema does not have are left out.
    let mut columns: Vec<(&str, Value)> = vec![
        ("playOrder", int(t.track_no.map(i64::from))),
        ("length", Value::Integer(duration.round() as i64)),
        ("bpm", int(bpm.map(|b| b as i64))),
        ("year", int(t.year.map(i64::from))),
        ("path", Value::Text(library_path(et))),
        ("filename", Value::Text(filename)),
        ("bitrate", int(t.bitrate.map(i64::from))),
        ("bpmAnalyzed", bpm.map_or(Value::Null, Value::Real)),
        ("albumArtId", Value::Integer(1)),
        ("fileBytes", int(file_size.map(|s| s as i64))),
        ("title", Value::Text(title)),
        ("artist", text(&t.artist)),
        ("album", text(&t.album)),
        ("genre", text(&t.genre)),
        ("comment", text(&t.comment)),
        ("key", int(t.key.map(engine_key))),
        ("rating", Value::Integer(i64::from(t.rating.min(5)) * 20)),
        ("isPlayed", Value::Integer(0)),
        ("fileType", Value::Text(file_type)),
        ("isAnalyzed", Value::Integer(1)),
        ("dateCreated", Value::Integer(created)),
        ("dateAdded", Value::Integer(added)),
        ("isAvailable", Value::Integer(1)),
        ("isMetadataOfPackedTrackChanged", Value::Integer(0)),
        ("isPerfomanceDataOfPackedTrackChanged", Value::Integer(0)),
        ("isMetadataImported", Value::Integer(1)),
        ("pdbImportKey", Value::Integer(0)),
        ("isBeatGridLocked", Value::Integer(i64::from(locked))),
        ("originDatabaseUuid", Value::Text(uuid.to_string())),
        ("originTrackId", Value::Integer(0)),
        ("streamingFlags", Value::Integer(0)),
        ("explicitLyrics", Value::Integer(0)),
        ("lastEditTime", Value::Integer(opts.now)),
    ];
    if !layout.performance_table {
        columns.extend(performance.iter().cloned());
    }
    columns.retain(|(c, _)| layout.track_columns.contains(*c));
    let names: Vec<&str> = columns.iter().map(|c| c.0).collect();
    let sql = format!(
        "INSERT INTO Track ({}) VALUES ({})",
        names.join(", "),
        vec!["?"; names.len()].join(", ")
    );
    tx.execute(
        &sql,
        rusqlite::params_from_iter(columns.into_iter().map(|c| c.1)),
    )?;
    let id = tx.last_insert_rowid();

    if layout.performance_table {
        // The schema's trigger has created the row.
        let sets: Vec<String> = performance.iter().map(|c| format!("{} = ?", c.0)).collect();
        let mut values: Vec<Value> = performance.into_iter().map(|c| c.1).collect();
        values.push(Value::Integer(id));
        tx.execute(
            &format!(
                "UPDATE PerformanceData SET {} WHERE trackId = ?",
                sets.join(", ")
            ),
            rusqlite::params_from_iter(values),
        )?;
    }
    Ok(id)
}

fn waveform_for(
    et: &ExportTrack,
    lib: Option<&Library>,
    warnings: &mut Vec<Warning>,
) -> Option<Waveform> {
    let stored = lib.and_then(|l| l.waveform(et.track.id).ok().flatten());
    match stored {
        Some(w) if w.version == analysis::waveform::VERSION => Some(w),
        _ => match decode::decode_mono(Path::new(&et.track.path), analysis::ANALYSIS_RATE) {
            Ok(d) => Some(analysis::waveform::compute(&d.samples, d.rate)),
            Err(_) => {
                warnings.push(Warning::new(
                    WarningKind::MissingFile,
                    format!("{}: no waveform (file not readable)", et.track.path),
                ));
                None
            }
        },
    }
}

fn add_nodes(
    tx: &rusqlite::Transaction<'_>,
    nodes: &[ImportedNode],
    parent: i64,
    ids: &[i64],
    uuid: &str,
    stamp: &mut i64,
    warnings: &mut Vec<Warning>,
) -> Result<()> {
    let mut taken = HashSet::new();
    for n in nodes {
        // Names must be unique per parent and must not contain ';' (path separator).
        let base = match n.name.trim().replace(';', ",") {
            s if s.is_empty() => "Unnamed".to_string(),
            s => s,
        };
        let mut title = base.clone();
        let mut k = 1;
        while !taken.insert(title.to_lowercase()) {
            k += 1;
            title = format!("{base} ({k})");
        }
        // nextListId 0 = append at the end; the schema's triggers relink the previous list.
        tx.execute(
            "INSERT INTO Playlist (title, parentListId, isPersisted, nextListId, lastEditTime, \
             isExplicitlyExported) VALUES (?, ?, 1, 0, ?, 1)",
            params![title, parent, timestamp_text(*stamp)],
        )?;
        let list = tx.last_insert_rowid();
        if n.kind != NodeKind::Folder {
            let mut seen = HashSet::new();
            let mut entities = Vec::new();
            for &i in &n.tracks {
                if !seen.insert(ids[i]) {
                    warnings.push(Warning::new(
                        WarningKind::Skipped,
                        format!(
                            "{}: a track appears twice – Engine DJ keeps it once",
                            n.name
                        ),
                    ));
                    continue;
                }
                tx.execute(
                    "INSERT INTO PlaylistEntity (listId, trackId, databaseUuid, nextEntityId, \
                     membershipReference) VALUES (?, ?, ?, 0, 0)",
                    params![list, ids[i], uuid],
                )?;
                entities.push(tx.last_insert_rowid());
            }
            for w in entities.windows(2) {
                tx.execute(
                    "UPDATE PlaylistEntity SET nextEntityId = ? WHERE id = ?",
                    params![w[1], w[0]],
                )?;
            }
        }
        add_nodes(tx, &n.children, list, ids, uuid, stamp, warnings)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Performance data blobs.

fn compress(data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    let mut z = ZlibEncoder::new(out.split_off(4), Compression::default());
    z.write_all(data).expect("in-memory zlib");
    out.extend(z.finish().expect("in-memory zlib"));
    out
}

fn track_data(rate: f64, samples: i64, key: i32) -> Vec<u8> {
    let mut d = Vec::with_capacity(44);
    d.extend_from_slice(&rate.to_be_bytes());
    d.extend_from_slice(&samples.to_be_bytes());
    d.extend_from_slice(&key.to_be_bytes());
    for _ in 0..3 {
        d.extend_from_slice(&0f64.to_be_bytes()); // average loudness low/mid/high: unknown
    }
    compress(&d)
}

/// 1024 points `(low, mid, high)` taken from OpenCrate's detail waveform (150 points/s).
fn overview(w: Option<&Waveform>, samples: i64, rate: f64) -> Vec<u8> {
    let qn = (rate as i64 / 210) * 2;
    let points: Vec<[u8; 3]> = match w {
        Some(w) if samples > 0 && qn > 0 && w.detail.len() >= 4 => {
            let detail: Vec<&[u8]> = w.detail.chunks_exact(4).collect();
            let rounded = (samples / qn * qn) as f64;
            let spe = rounded / OVERVIEW_SIZE as f64;
            (0..OVERVIEW_SIZE)
                .map(|i| {
                    let a = (i as f64 * spe / rate * 150.0) as usize;
                    let b = (((i + 1) as f64 * spe / rate * 150.0) as usize).max(a + 1);
                    let mut p = [0u8; 3];
                    for d in detail.iter().take(b.min(detail.len())).skip(a) {
                        for k in 0..3 {
                            p[k] = p[k].max(d[k + 1]);
                        }
                    }
                    p
                })
                .collect()
        }
        _ => Vec::new(),
    };
    let spe = if points.is_empty() {
        0.0
    } else {
        (samples / qn * qn) as f64 / OVERVIEW_SIZE as f64
    };
    let mut d = Vec::with_capacity(27 + 3 * points.len());
    d.extend_from_slice(&(points.len() as i64).to_be_bytes());
    d.extend_from_slice(&(points.len() as i64).to_be_bytes());
    d.extend_from_slice(&spe.to_be_bytes());
    let mut max = [0u8; 3];
    for p in &points {
        d.extend_from_slice(p);
        for k in 0..3 {
            max[k] = max[k].max(p[k]);
        }
    }
    d.extend_from_slice(&max);
    compress(&d)
}

/// Engine beat grid: `(beat index, sample offset)`. Index 0, 4, 8 … are downbeats; the first
/// marker sits 4 beats before index 0 (before the track start), the last one after the end.
pub(crate) fn grid(markers: &[BeatMarker], rate: f64, samples: i64) -> Vec<(i64, f64)> {
    let ms = beatgrid::non_negative(markers);
    let ms: Vec<&BeatMarker> = ms.iter().filter(|m| m.bpm > 0.0).collect();
    let Some(first) = ms.first() else {
        return Vec::new();
    };
    let mut out: Vec<(i64, f64)> = Vec::new();
    let mut index = i64::from(first.beat_in_bar.clamp(1, 4)) - 1;
    for (j, m) in ms.iter().enumerate() {
        if j > 0 {
            let prev = ms[j - 1];
            index += ((m.position_sec - prev.position_sec) * prev.bpm / 60.0)
                .round()
                .max(1.0) as i64;
        }
        out.push((index, m.position_sec * rate));
    }
    let last = ms[ms.len() - 1];
    let spb = 60.0 / last.bpm * rate;
    let (li, ls) = out[out.len() - 1];
    let n = (((samples as f64) - ls) / spb).ceil().max(1.0) as i64;
    out.push((li + n, ls + n as f64 * spb));
    // First marker: index -4.
    let spb0 = (out[1].1 - out[0].1) / (out[1].0 - out[0].0) as f64;
    out[0].1 -= (4 + out[0].0) as f64 * spb0;
    out[0].0 = -4;
    out
}

fn beat_data(markers: &[BeatMarker], rate: f64, samples: i64) -> Vec<u8> {
    let g = grid(markers, rate, samples);
    let encode = |d: &mut Vec<u8>| {
        d.extend_from_slice(&(g.len() as i64).to_be_bytes());
        for (j, (index, offset)) in g.iter().enumerate() {
            let beats = g.get(j + 1).map_or(0, |n| n.0 - index) as i32;
            d.extend_from_slice(&offset.to_le_bytes());
            d.extend_from_slice(&index.to_le_bytes());
            d.extend_from_slice(&beats.to_le_bytes());
            d.extend_from_slice(&0i32.to_le_bytes());
        }
    };
    let mut d = Vec::new();
    d.extend_from_slice(&rate.to_be_bytes());
    d.extend_from_slice(&(samples as f64).to_be_bytes());
    d.push(u8::from(!g.is_empty()));
    encode(&mut d); // default grid
    encode(&mut d); // adjusted grid
    d.extend_from_slice(&[0; 9]); // as in real Engine data
    compress(&d)
}

/// Label as Engine stores it: one length byte, at most 255 bytes of UTF-8.
fn label(s: &str, out: &mut Vec<u8>) {
    let mut end = s.len().min(255);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    out.push(end as u8);
    out.extend_from_slice(&s.as_bytes()[..end]);
}

fn argb(rgb: u32) -> [u8; 4] {
    [0xFF, (rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}

fn quick_cues(cues: &[Cue], rate: f64) -> Vec<u8> {
    let (hot, _) = pads::assign(cues);
    let mut d = Vec::new();
    d.extend_from_slice(&8i64.to_be_bytes());
    for slot in 0..8u8 {
        match hot.iter().find(|h| h.0 == slot) {
            Some((_, c)) => {
                label(&c.label, &mut d);
                d.extend_from_slice(&(c.start_sec * rate).to_be_bytes());
                d.extend_from_slice(&argb(c.color.unwrap_or(PAD_COLORS[usize::from(slot)])));
            }
            None => {
                label("", &mut d);
                d.extend_from_slice(&EMPTY_POSITION.to_be_bytes());
                d.extend_from_slice(&[0; 4]);
            }
        }
    }
    // Main cue: the load cue, else the first hot cue, else the track start.
    let main = cues
        .iter()
        .find(|c| c.kind == CueKind::Load)
        .or_else(|| hot.first().map(|h| h.1))
        .map_or(0.0, |c| c.start_sec * rate);
    d.extend_from_slice(&main.to_be_bytes()); // adjusted
    d.push(1);
    d.extend_from_slice(&main.to_be_bytes()); // default
    compress(&d)
}

/// Not compressed, little-endian.
fn loops(cues: &[Cue], rate: f64) -> Vec<u8> {
    let (_, loops) = pads::assign(cues);
    let mut d = Vec::new();
    d.extend_from_slice(&8i64.to_le_bytes());
    for slot in 0..8u8 {
        match loops.iter().find(|l| l.0 == slot) {
            Some((_, c)) => {
                label(&c.label, &mut d);
                d.extend_from_slice(&(c.start_sec * rate).to_le_bytes());
                d.extend_from_slice(&((c.start_sec + c.length_sec) * rate).to_le_bytes());
                d.extend_from_slice(&[1, 1]);
                d.extend_from_slice(&argb(c.color.unwrap_or(PAD_COLORS[usize::from(slot)])));
            }
            None => {
                label("", &mut d);
                d.extend_from_slice(&EMPTY_POSITION.to_le_bytes());
                d.extend_from_slice(&EMPTY_POSITION.to_le_bytes());
                d.extend_from_slice(&[0; 6]);
            }
        }
    }
    d
}

fn random_u64() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    RandomState::new().hash_one((t, std::process::id()))
}

fn uuid_v4() -> String {
    let (a, b) = (random_u64(), random_u64());
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_be_bytes());
    bytes[8..].copy_from_slice(&b.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let h: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_app_offers_every_schema() {
        let view = include_str!("../../../../ui/src/components/ExportView.svelte");
        for s in SCHEMAS {
            assert!(
                view.contains(&format!("id: '{}', label: '{}'", s.version, s.engine)),
                "ExportView.svelte lacks {} ({})",
                s.version,
                s.engine
            );
        }
        assert!(schema(None).unwrap().version == DEFAULT_SCHEMA);
    }

    #[test]
    fn keys_follow_the_circle_of_fifths() {
        let k = |s: &str| engine_key(s.parse().unwrap());
        assert_eq!(k("C"), 0);
        assert_eq!(k("Am"), 1);
        assert_eq!(k("G"), 2);
        assert_eq!(k("Em"), 3);
        assert_eq!(k("C#m"), 9);
        assert_eq!(k("F#"), 12);
        assert_eq!(k("Dm"), 23);
    }

    #[test]
    fn grid_is_normalised_like_libdjinterop() {
        // 120 BPM at 44.1 kHz = 22050 samples per beat; first beat 0.5 s is beat 2 of a bar.
        let m = BeatMarker {
            position_sec: 0.5,
            bpm: 120.0,
            beat_in_bar: 2,
        };
        let g = grid(&[m], 44_100.0, 44_100 * 10);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].0, -4);
        // Index 1 at 22050 samples → index -4 five beats earlier.
        assert!((g[0].1 - (22_050.0 - 5.0 * 22_050.0)).abs() < 1e-6);
        assert!(g[1].1 >= 441_000.0);
        assert_eq!((g[1].1 - 22_050.0) / 22_050.0, (g[1].0 - 1) as f64);
    }

    #[test]
    fn blobs_have_the_documented_sizes() {
        let raw = |b: Vec<u8>| {
            let n = u32::from_be_bytes(b[..4].try_into().unwrap()) as usize;
            let mut out = Vec::new();
            std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(&b[4..]), &mut out)
                .unwrap();
            assert_eq!(out.len(), n);
            out
        };
        assert_eq!(raw(track_data(44_100.0, 1000, 3)).len(), 44);
        let cues = [
            Cue::hot_cue(1, 1.0).with_label("A"),
            Cue::looped(None, 2.0, 1.0),
        ];
        // 8 cues: 13 bytes each + label; + 25.
        assert_eq!(raw(quick_cues(&cues, 44_100.0)).len(), 8 + 8 * 13 + 1 + 17);
        assert_eq!(loops(&cues, 44_100.0).len(), 8 + 8 * 23);
        let b = raw(beat_data(&[BeatMarker::new(0.0, 120.0)], 44_100.0, 441_000));
        // 33 + 24 per marker (libdjinterop), plus the 9 trailing zero bytes.
        assert_eq!(b.len(), 33 + 24 * 4 + 9);
        assert!(uuid_v4().len() == 36 && uuid_v4() != uuid_v4());
    }
}

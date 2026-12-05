// SPDX-License-Identifier: GPL-3.0-or-later
//! Gig cues: reads the cues from a USB stick that was played on CDJs/XDJs (rekordbox device
//! export) or Engine DJ players, and offers the ones the library does not know yet.
//!
//! The stick is only read. Rekordbox: `export.pdb` (via rekordcrate) for the track list and the
//! cue lists (`PCO2`, else `PCOB`) of each track's `ANLZ0000.EXT`/`.DAT`. Engine DJ:
//! `Engine Library/Database2/m.db`, copied to a temporary folder first.
//!
//! Stick tracks are matched to library tracks by file name, then by artist and title; the
//! duration must agree within a few seconds. A stick cue is "known" when the library has a cue
//! (or loop) at the same position. Unknown stick cues are added; a hot cue on a pad that holds
//! another cue in the library replaces that cue (the stick has the state of the gig). Library
//! cues that are missing on the stick are kept.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::db::Library;
use crate::export::anlz::LABEL_COLORS;
use crate::export::paths::sanitize_component;
use crate::model::{Cue, CueKind, HOT_CUE_SLOTS, Rgb, Track, TrackId};
use crate::{Error, Result};

/// Positions closer than this are the same cue (rekordbox stores milliseconds).
const SAME_POSITION: f64 = 0.02;
/// Allowed difference of the durations of a stick track and a library track.
const SAME_DURATION: f64 = 3.0;

/// A track found on the stick.
#[derive(Debug, Clone, PartialEq)]
pub struct StickTrack {
    /// Path on the stick, relative to its root.
    pub path: String,
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<f64>,
    pub cues: Vec<Cue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchedBy {
    FileName,
    ArtistTitle,
}

/// Cue changes for one library track.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GigCueTrack {
    pub track_id: TrackId,
    pub stick_path: String,
    pub matched_by: MatchedBy,
    /// Stick cues the library does not have.
    pub added: Vec<Cue>,
    /// Library cues that are replaced (their pad holds another cue on the stick).
    pub replaced: Vec<Cue>,
    /// The track's cues after applying.
    pub cues: Vec<Cue>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GigCueReport {
    /// `rekordbox`, `engine` or both.
    pub sources: Vec<&'static str>,
    pub stick_tracks: usize,
    pub matched: usize,
    /// Stick paths without a (unique) library track.
    pub unmatched: Vec<String>,
    /// Matched tracks with changes.
    pub tracks: Vec<GigCueTrack>,
}

/// Reads all tracks with their cues from the stick at `root`.
pub fn read(root: &Path) -> Result<(Vec<&'static str>, Vec<StickTrack>)> {
    let mut sources = Vec::new();
    let mut tracks = Vec::new();
    if root.join("PIONEER/rekordbox/export.pdb").is_file() {
        tracks.extend(read_rekordbox(root)?);
        sources.push("rekordbox");
    }
    if root.join(crate::export::engine::DATABASE).is_file() {
        tracks.extend(read_engine(root)?);
        sources.push("engine");
    }
    if sources.is_empty() {
        return Err(Error::Invalid(format!(
            "{}: no rekordbox (PIONEER/rekordbox/export.pdb) or Engine DJ (Engine \
             Library/Database2/m.db) export found",
            root.display()
        )));
    }
    Ok((sources, tracks))
}

/// Reads the stick and compares it with the library.
pub fn scan(lib: &Library, root: &Path) -> Result<GigCueReport> {
    let (sources, stick) = read(root)?;
    compare(lib, sources, &stick)
}

pub fn compare(
    lib: &Library,
    sources: Vec<&'static str>,
    stick: &[StickTrack],
) -> Result<GigCueReport> {
    let tracks = lib.tracks()?;
    let index = Index::new(&tracks);
    let mut report = GigCueReport {
        sources,
        stick_tracks: stick.len(),
        ..Default::default()
    };
    for st in stick {
        let Some((id, by)) = index.find(st) else {
            report.unmatched.push(st.path.clone());
            continue;
        };
        report.matched += 1;
        let (cues, added, replaced) = merge(&lib.cues(id)?, &st.cues);
        if !added.is_empty() {
            report.tracks.push(GigCueTrack {
                track_id: id,
                stick_path: st.path.clone(),
                matched_by: by,
                added,
                replaced,
                cues,
            });
        }
    }
    Ok(report)
}

/// Writes the merged cues (atomically).
pub fn apply(lib: &Library, tracks: &[(TrackId, Vec<Cue>)]) -> Result<usize> {
    lib.transaction(|lib| {
        for (id, cues) in tracks {
            lib.set_cues(*id, cues)?;
        }
        Ok(tracks.len())
    })
}

// ---- Matching -------------------------------------------------------------------------------

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn fold(s: &str) -> String {
    s.trim().to_lowercase()
}

struct Index<'a> {
    by_name: HashMap<String, Vec<&'a Track>>,
    by_artist_title: HashMap<(String, String), Vec<&'a Track>>,
}

impl<'a> Index<'a> {
    fn new(tracks: &'a [Track]) -> Self {
        let mut by_name: HashMap<String, Vec<&Track>> = HashMap::new();
        let mut by_artist_title: HashMap<(String, String), Vec<&Track>> = HashMap::new();
        for t in tracks {
            let name = file_name(&t.path);
            by_name.entry(fold(name)).or_default().push(t);
            // The export may have cleaned up the name for FAT32 sticks.
            let clean = fold(&sanitize_component(name));
            if clean != fold(name) {
                by_name.entry(clean).or_default().push(t);
            }
            if !t.title.trim().is_empty() {
                by_artist_title
                    .entry((fold(&t.artist), fold(&t.title)))
                    .or_default()
                    .push(t);
            }
        }
        Self {
            by_name,
            by_artist_title,
        }
    }

    fn find(&self, st: &StickTrack) -> Option<(TrackId, MatchedBy)> {
        let fits = |t: &&&Track| match (t.duration_sec, st.duration_sec) {
            (Some(a), Some(b)) => (a - b).abs() <= SAME_DURATION,
            _ => true,
        };
        let unique = |list: Option<&Vec<&Track>>| -> Option<TrackId> {
            let found: Vec<_> = list?.iter().filter(fits).collect();
            match found.as_slice() {
                [t] => Some(t.id),
                // The same file name may have been indexed twice (original and cleaned up).
                [a, rest @ ..] if rest.iter().all(|t| t.id == a.id) => Some(a.id),
                _ => None,
            }
        };
        let name = fold(file_name(&st.path));
        // Exported copies of tracks with the same name get " (2)" etc.; try without it too.
        let unnumbered = strip_number(&name);
        unique(self.by_name.get(&name))
            .or_else(|| unique(self.by_name.get(&unnumbered)))
            .map(|id| (id, MatchedBy::FileName))
            .or_else(|| {
                if st.title.trim().is_empty() {
                    return None;
                }
                unique(
                    self.by_artist_title
                        .get(&(fold(&st.artist), fold(&st.title))),
                )
                .map(|id| (id, MatchedBy::ArtistTitle))
            })
    }
}

/// `name (2).mp3` → `name.mp3`
fn strip_number(name: &str) -> String {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let stem = match stem.rsplit_once(" (") {
        Some((base, n)) if n.ends_with(')') && n[..n.len() - 1].parse::<u32>().is_ok() => base,
        _ => stem,
    };
    if ext.is_empty() {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    }
}

// ---- Merging --------------------------------------------------------------------------------

fn is_loop(c: &Cue) -> bool {
    c.kind == CueKind::Loop && c.length_sec > 0.0
}

fn same(a: &Cue, b: &Cue) -> bool {
    is_loop(a) == is_loop(b)
        && (a.start_sec - b.start_sec).abs() <= SAME_POSITION
        && (!is_loop(a) || (a.length_sec - b.length_sec).abs() <= SAME_POSITION)
}

/// Pad of a cue in the shared 8-pad numbering (hot cues only; loops use their own slots).
fn pad(c: &Cue) -> Option<u8> {
    match c.kind {
        CueKind::HotCue => c.slot,
        _ => None,
    }
}

fn loop_slot(c: &Cue) -> Option<u8> {
    if is_loop(c) { c.slot } else { None }
}

/// `(result, added, replaced)`
fn merge(library: &[Cue], stick: &[Cue]) -> (Vec<Cue>, Vec<Cue>, Vec<Cue>) {
    let mut cues: Vec<Cue> = library.to_vec();
    let mut added = Vec::new();
    let mut replaced = Vec::new();
    let fades = |c: &Cue| matches!(c.kind, CueKind::FadeIn | CueKind::FadeOut);
    for s in stick {
        if library.iter().any(|l| !fades(l) && same(l, s)) || added.iter().any(|a| same(a, s)) {
            continue;
        }
        let mut new = s.clone();
        new.id = 0;
        new.track_id = 0;
        // A pad (or loop slot) holds one cue: the stick's wins.
        let taken = |l: &Cue| {
            (pad(&new).is_some() && pad(l) == pad(&new))
                || (loop_slot(&new).is_some() && loop_slot(l) == loop_slot(&new))
        };
        if let Some(i) = cues.iter().position(taken) {
            let old = cues.remove(i);
            // Keep the name and colour of the cue on that pad when the player has none.
            if new.label.is_empty() {
                new.label.clone_from(&old.label);
            }
            if new.color.is_none() {
                new.color = old.color;
            }
            replaced.push(old);
        }
        added.push(new.clone());
        cues.push(new);
    }
    cues.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    (cues, added, replaced)
}

// ---- Rekordbox ------------------------------------------------------------------------------

fn read_rekordbox(root: &Path) -> Result<Vec<StickTrack>> {
    let mut export = rekordcrate::DeviceExport::open(root)
        .map_err(|e| Error::Invalid(format!("rekordbox export: {e}")))?;
    let tracks = export
        .tracks()
        .map_err(|e| Error::Invalid(format!("rekordbox export: {e}")))?;
    let anlz = root.join("PIONEER/USBANLZ");
    Ok(tracks
        .into_iter()
        .map(|(_, t)| {
            let dir = anlz.join(rekordcrate::device::layout::anlz_folder(&t.file_path));
            // EXT has names and colours (PCO2); older exports only have DAT (PCOB).
            let cues = ["ANLZ0000.EXT", "ANLZ0000.DAT"]
                .iter()
                .filter_map(|f| std::fs::read(dir.join(f)).ok())
                .map(|data| anlz_cues(&data))
                .find(|c| !c.is_empty())
                .unwrap_or_default();
            StickTrack {
                path: t.file_path.trim_start_matches('/').to_string(),
                title: t.title,
                artist: t.artist,
                duration_sec: (t.duration_secs > 0).then_some(f64::from(t.duration_secs)),
                cues,
            }
        })
        .collect())
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

/// Sections of an ANLZ file: `(fourcc, whole section)`.
fn sections(d: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    if d.get(0..4) != Some(b"PMAI") {
        return out;
    }
    let Some(mut at) = be32(d, 4).map(|v| v as usize) else {
        return out;
    };
    while let (Some(kind), Some(len)) = (d.get(at..at + 4), be32(d, at + 8)) {
        let len = len as usize;
        if len < 12 || at + len > d.len() {
            break;
        }
        out.push((kind, &d[at..at + len]));
        at += len;
    }
    out
}

fn ms(v: u32) -> f64 {
    f64::from(v) / 1000.0
}

/// Cues from `PCO2` sections if there are any, else from `PCOB`.
fn anlz_cues(d: &[u8]) -> Vec<Cue> {
    let secs = sections(d);
    let extended: Vec<_> = secs.iter().filter(|s| s.0 == b"PCO2").collect();
    let mut cues = Vec::new();
    if !extended.is_empty() {
        for (_, s) in extended {
            let Some(header) = be32(s, 4).map(|v| v as usize) else {
                continue;
            };
            let mut at = header;
            while s.get(at..at + 4) == Some(b"PCP2") {
                let Some(len) = be32(s, at + 8).map(|v| v as usize) else {
                    break;
                };
                if len < 44 || at + len > s.len() {
                    break;
                }
                let e = &s[at..at + len];
                if let Some(c) = pcp2(e) {
                    cues.push(c);
                }
                at += len;
            }
        }
    } else {
        for (_, s) in secs.iter().filter(|s| s.0 == b"PCOB") {
            let Some(header) = be32(s, 4).map(|v| v as usize) else {
                continue;
            };
            let mut at = header;
            while s.get(at..at + 4) == Some(b"PCPT") {
                let Some(len) = be32(s, at + 8).map(|v| v as usize) else {
                    break;
                };
                if len < 40 || at + len > s.len() {
                    break;
                }
                let e = &s[at..at + len];
                if let (Some(hot), Some(time), Some(end)) = (be32(e, 12), be32(e, 32), be32(e, 36))
                {
                    cues.push(cue(hot, e[28] == 2, time, end, String::new(), None));
                }
                at += len;
            }
        }
    }
    cues
}

fn pcp2(e: &[u8]) -> Option<Cue> {
    let hot = be32(e, 12)?;
    let is_loop = *e.get(16)? == 2;
    let time = be32(e, 20)?;
    let end = be32(e, 24)?;
    let memory_color = *e.get(28)?;
    let len_comment = be32(e, 40)? as usize;
    let comment = e.get(44..44 + len_comment).unwrap_or_default();
    let units: Vec<u16> = comment
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    let label = String::from_utf16_lossy(&units);
    let color = if hot > 0 {
        e.get(45 + len_comment..48 + len_comment)
            .map(|c| (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]))
            .filter(|&rgb| rgb != 0)
    } else {
        (1..=8)
            .contains(&memory_color)
            .then(|| LABEL_COLORS[usize::from(memory_color - 1)])
    };
    Some(cue(hot, is_loop, time, end, label, color))
}

fn cue(hot: u32, is_loop: bool, time: u32, end: u32, label: String, color: Option<Rgb>) -> Cue {
    let is_loop = is_loop && end != u32::MAX && end > time;
    let slot = (1..=u32::from(HOT_CUE_SLOTS))
        .contains(&hot)
        .then(|| (hot - 1) as u8);
    Cue {
        id: 0,
        track_id: 0,
        kind: match (is_loop, slot) {
            (true, _) => CueKind::Loop,
            (false, Some(_)) => CueKind::HotCue,
            (false, None) => CueKind::Memory,
        },
        // Rekordbox loops share the pads with hot cues; OpenCrate keeps loop slots apart, so a
        // looping pad keeps its number as loop slot.
        slot,
        start_sec: ms(time),
        length_sec: if is_loop { ms(end) - ms(time) } else { 0.0 },
        label,
        color,
    }
}

// ---- Engine DJ ------------------------------------------------------------------------------

fn read_engine(root: &Path) -> Result<Vec<StickTrack>> {
    let db = root.join(crate::export::engine::DATABASE);
    let tmp = tempfile::tempdir()?;
    let copy = tmp.path().join("m.db");
    std::fs::copy(&db, &copy)?;
    for suffix in ["-wal", "-shm"] {
        let side = format!("{}{suffix}", db.display());
        if Path::new(&side).is_file() {
            std::fs::copy(&side, format!("{}{suffix}", copy.display()))?;
        }
    }
    let conn = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let separate: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'PerformanceData'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)?;
    let sql = if separate {
        "SELECT t.id, t.path, t.title, t.artist, t.length, p.trackData, p.quickCues, p.loops \
         FROM Track t LEFT JOIN PerformanceData p ON p.trackId = t.id"
    } else {
        "SELECT id, path, title, artist, length, trackData, quickCues, loops FROM Track"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            r.get::<_, Option<f64>>(4)?,
            r.get::<_, Option<Vec<u8>>>(5)?,
            r.get::<_, Option<Vec<u8>>>(6)?,
            r.get::<_, Option<Vec<u8>>>(7)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (path, title, artist, length, track_data, quick, loops) = row?;
        let rate = track_data
            .as_deref()
            .and_then(uncompress)
            .and_then(|d| Some(f64::from_be_bytes(d.get(0..8)?.try_into().ok()?)))
            .filter(|r| *r > 0.0);
        let mut cues = Vec::new();
        if let Some(rate) = rate {
            if let Some(d) = quick.as_deref().and_then(uncompress) {
                cues.extend(engine_quick_cues(&d, rate));
            }
            if let Some(d) = loops.as_deref() {
                cues.extend(engine_loops(d, rate));
            }
        }
        out.push(StickTrack {
            // Engine paths are relative to "Engine Library" ("../Contents/…").
            path: path.trim_start_matches("../").to_string(),
            title,
            artist,
            duration_sec: length.filter(|l| *l > 0.0),
            cues,
        });
    }
    Ok(out)
}

/// Engine blobs: 4-byte big-endian length, then a zlib stream.
fn uncompress(blob: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(blob.get(4..)?)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

struct Reader<'a> {
    d: &'a [u8],
    at: usize,
    little: bool,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.d.get(self.at..self.at + n)?;
        self.at += n;
        Some(s)
    }
    fn i64(&mut self) -> Option<i64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(if self.little {
            i64::from_le_bytes(b)
        } else {
            i64::from_be_bytes(b)
        })
    }
    fn f64(&mut self) -> Option<f64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(if self.little {
            f64::from_le_bytes(b)
        } else {
            f64::from_be_bytes(b)
        })
    }
    fn label(&mut self) -> Option<String> {
        let n = usize::from(*self.take(1)?.first()?);
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn argb(&mut self) -> Option<Option<Rgb>> {
        let b = self.take(4)?;
        let rgb = (u32::from(b[1]) << 16) | (u32::from(b[2]) << 8) | u32::from(b[3]);
        Some((b[0] != 0).then_some(rgb))
    }
}

fn engine_quick_cues(d: &[u8], rate: f64) -> Vec<Cue> {
    let mut r = Reader {
        d,
        at: 0,
        little: false,
    };
    let mut out = Vec::new();
    let n = r.i64().unwrap_or(0).clamp(0, 16) as u8;
    for slot in 0..n {
        let (Some(label), Some(pos), Some(color)) = (r.label(), r.f64(), r.argb()) else {
            break;
        };
        if pos >= 0.0 && slot < HOT_CUE_SLOTS {
            out.push(Cue {
                label,
                color,
                ..Cue::hot_cue(slot, pos / rate)
            });
        }
    }
    out
}

fn engine_loops(d: &[u8], rate: f64) -> Vec<Cue> {
    let mut r = Reader {
        d,
        at: 0,
        little: true,
    };
    let mut out = Vec::new();
    let n = r.i64().unwrap_or(0).clamp(0, 16) as u8;
    for slot in 0..n {
        let (Some(label), Some(start), Some(end), Some(set), Some(color)) = (
            r.label(),
            r.f64(),
            r.f64(),
            r.take(2).map(|s| s[0] != 0 && s[1] != 0),
            r.argb(),
        ) else {
            break;
        };
        if set && start >= 0.0 && end > start && slot < HOT_CUE_SLOTS {
            out.push(Cue {
                id: 0,
                track_id: 0,
                kind: CueKind::Loop,
                slot: Some(slot),
                start_sec: start / rate,
                length_sec: (end - start) / rate,
                label,
                color,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hot(slot: u8, at: f64) -> Cue {
        Cue::hot_cue(slot, at)
    }

    fn memory(at: f64) -> Cue {
        Cue {
            kind: CueKind::Memory,
            slot: None,
            ..hot(0, at)
        }
    }

    #[test]
    fn known_cues_are_skipped_and_pads_are_replaced() {
        let mut named = hot(1, 30.0);
        named.label = "Drop".into();
        let library = vec![hot(0, 10.0), named, memory(50.0)];
        let stick = vec![
            hot(0, 10.004), // same as library
            hot(1, 32.0),   // moved on the player
            hot(2, 40.0),   // new pad
            memory(50.0),   // known
            memory(60.0),   // new memory cue
            hot(4, 50.0),   // the memory cue at 50 s on a pad (Engine): known
        ];
        let (cues, added, replaced) = merge(&library, &stick);
        assert_eq!(added.len(), 3);
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].start_sec, 30.0);
        let moved = cues.iter().find(|c| c.slot == Some(1)).unwrap();
        assert_eq!(moved.start_sec, 32.0);
        assert_eq!(moved.label, "Drop", "the pad keeps its name");
        assert_eq!(cues.len(), 5);
        assert!(cues.windows(2).all(|w| w[0].start_sec <= w[1].start_sec));
    }

    #[test]
    fn numbered_export_names() {
        assert_eq!(strip_number("track (2).mp3"), "track.mp3");
        assert_eq!(strip_number("track (live).mp3"), "track (live).mp3");
        assert_eq!(strip_number("track.mp3"), "track.mp3");
    }

    #[test]
    fn rekordbox_cues_round_trip_through_anlz() {
        use crate::export::anlz::{AnlzInput, ext};
        let mut red = hot(0, 12.345);
        red.color = Some(0xe62828);
        red.label = "Intro".into();
        let looped = Cue {
            kind: CueKind::Loop,
            slot: Some(3),
            length_sec: 4.0,
            ..hot(3, 64.0)
        };
        let mut mem = memory(90.5);
        mem.color = Some(LABEL_COLORS[4]);
        let cues = vec![red.clone(), looped.clone(), mem.clone()];
        let input = AnlzInput {
            device_path: "/Contents/a.mp3",
            duration_sec: 120.0,
            file_size: 1000,
            is_mp3: true,
            markers: &[],
            cues: &cues,
            waveform: None,
        };
        let read = anlz_cues(&ext(&input));
        assert_eq!(read.len(), 3);
        let r0 = read.iter().find(|c| c.slot == Some(0)).unwrap();
        assert_eq!(r0.label, "Intro");
        assert_eq!(r0.color, Some(0xe62828));
        assert!((r0.start_sec - 12.345).abs() < 0.001);
        let rl = read.iter().find(|c| c.kind == CueKind::Loop).unwrap();
        assert_eq!(rl.slot, Some(3));
        assert!((rl.length_sec - 4.0).abs() < 0.001);
        let rm = read.iter().find(|c| c.kind == CueKind::Memory).unwrap();
        assert_eq!(rm.color, Some(LABEL_COLORS[4]));
    }
}

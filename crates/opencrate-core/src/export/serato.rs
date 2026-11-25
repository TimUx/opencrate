// SPDX-License-Identifier: GPL-3.0-or-later
//! Serato DJ export for an external drive.
//!
//! Serato keeps cues, loops, track colour and beatgrid *inside the audio files* (ID3 `GEOB`
//! frames for MP3/AIFF, freeform atoms for MP4/M4A, Vorbis comments for FLAC), and the crates in
//! `_Serato_/` at the root of the drive the files live on:
//! - `_Serato_/database V2`: the tracks on this drive (paths relative to the drive root),
//! - `_Serato_/Subcrates/<Parent%%Child>.crate`: one file per crate.
//!
//! Tag layout from the reverse-engineering of Jan Holthuis (github.com/Holzhaus/serato-tags,
//! MIT) and Mixxx's Serato support (`src/track/serato/`), checked against the sample files of
//! serato-tags. OpenCrate writes the tags only into copied files, unless the user explicitly
//! allows writing into the originals. An existing `_Serato_` folder that OpenCrate did not
//! create is never touched.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::AudioFile;
use lofty::flac::FlacFile;
use lofty::id3::v2::{BinaryFrame, Frame, FrameFlags, FrameId, GeneralEncapsulatedObject};
use lofty::id3::v2::{Id3v2Tag, Id3v2Version};
use lofty::iff::aiff::AiffFile;
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;

use super::paths::sanitize_component;
use super::{ExportSet, ExportTrack};
use crate::beatgrid;
use crate::import::{ImportedNode, Warning, WarningKind};
use crate::key::KeyNotation;
use crate::model::{BeatMarker, Cue, CueKind, HOT_CUE_SLOTS, NodeKind};
use crate::{Error, Result};

pub const DIR_NAME: &str = "_Serato_";
pub const DATABASE: &str = "_Serato_/database V2";
pub const CRATES_DIR: &str = "_Serato_/Subcrates";
/// Lists the crate files OpenCrate wrote, so a later export can replace exactly those.
pub const MARKER: &str = "_Serato_/OPENCRATE.txt";
const MARKER_HEADER: &str = "Written by OpenCrate";

/// Serato DJ Pro has 8 cue pads and 8 saved loops.
const LOOP_SLOTS: u8 = 8;

/// Refuses to touch a Serato library on the drive that OpenCrate did not create.
pub fn check_target(root: &Path) -> Result<()> {
    if root.join(DIR_NAME).exists() && !root.join(MARKER).exists() {
        return Err(Error::Invalid(format!(
            "{} already contains a Serato library (_Serato_) that was not written by OpenCrate – \
             use another drive or move the _Serato_ folder away yourself",
            root.display()
        )));
    }
    Ok(())
}

pub struct SeratoOptions {
    /// Set Serato's beatgrid lock on tracks with a grid.
    pub bpm_lock: bool,
    /// Write the tags into the audio files (copies, or originals when allowed).
    pub write_tags: bool,
    /// Copied files get the source's modification time back after tagging (incremental copy).
    pub restore_mtime_from: Vec<Option<PathBuf>>,
    pub now: i64,
}

/// Writes `_Serato_/` below `root` and the tags into the files under `root`.
pub fn write(set: &ExportSet, root: &Path, opts: &SeratoOptions) -> Result<Vec<Warning>> {
    check_target(root)?;
    let mut warnings = Vec::new();

    if opts.write_tags {
        for (i, et) in set.tracks.iter().enumerate() {
            let file = root.join(drive_path(et));
            if !file.is_file() {
                continue; // missing source or failed copy – already reported
            }
            match write_tags(&file, et, opts.bpm_lock) {
                Ok(()) => {}
                Err(TagError::Unsupported(ext)) => warnings.push(Warning::new(
                    WarningKind::UnsupportedCue,
                    format!(
                        "{}: Serato cues/beatgrid cannot be written into .{ext} files",
                        et.track.path
                    ),
                )),
                Err(TagError::Other(e)) => warnings.push(Warning::new(
                    WarningKind::InvalidValue,
                    format!("{}: Serato tags not written: {e}", file.display()),
                )),
            }
            if let Some(Some(src)) = opts.restore_mtime_from.get(i) {
                if let Ok(mtime) = fs::metadata(src).and_then(|m| m.modified()) {
                    let _ = fs::OpenOptions::new()
                        .write(true)
                        .open(&file)
                        .and_then(|f| f.set_modified(mtime));
                }
            }
            for c in dropped_cues(&et.cues) {
                warnings.push(Warning::new(
                    WarningKind::UnsupportedCue,
                    format!("{}: {c}", et.track.path),
                ));
            }
        }
    }

    // Crates: replace the ones OpenCrate wrote last time, never others.
    let crates_dir = root.join(CRATES_DIR);
    fs::create_dir_all(&crates_dir)?;
    if let Ok(old) = fs::read_to_string(root.join(MARKER)) {
        for name in old.lines().skip(1).filter(|l| l.ends_with(".crate")) {
            if !name.contains(['/', '\\']) {
                let _ = fs::remove_file(crates_dir.join(name));
            }
        }
    }
    let mut written = Vec::new();
    let mut taken = HashSet::new();
    write_crates(set, &set.nodes, "", &crates_dir, &mut taken, &mut written)?;

    super::write_atomic(&root.join(DATABASE), |w| {
        w.write_all(&database(set, opts.bpm_lock, opts.now))
    })?;
    let mut marker = format!(
        "{MARKER_HEADER} {} – OpenCrate may replace database V2 and these crates:\n",
        crate::VERSION
    );
    for name in &written {
        marker += name;
        marker.push('\n');
    }
    fs::write(root.join(MARKER), marker)?;
    Ok(warnings)
}

/// Path relative to the drive root with `/` separators, as Serato stores it.
fn drive_path(et: &ExportTrack) -> String {
    et.target.slashed().trim_start_matches('/').to_string()
}

// ---------------------------------------------------------------------------------------------
// database V2 and crates: a flat list of `[tag: 4 ASCII][len: u32 BE][data]` fields.
// Tags starting with `t`/`p` hold UTF-16BE text, `u` a u32, `b` a byte, `o` nested fields.

fn field(tag: &[u8; 4], data: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(tag);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

fn text(tag: &[u8; 4], s: &str, out: &mut Vec<u8>) {
    let data: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
    field(tag, &data, out);
}

fn database(set: &ExportSet, bpm_lock: bool, now: i64) -> Vec<u8> {
    let mut out = Vec::new();
    text(b"vrsn", "2.0/Serato Scratch LIVE Database", &mut out);
    for et in &set.tracks {
        let t = &et.track;
        let path = drive_path(et);
        let mut o = Vec::new();
        let ext = path
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        text(b"ttyp", &ext, &mut o);
        text(b"pfil", &path, &mut o);
        let title = if t.title.is_empty() {
            t.file_name()
        } else {
            &t.title
        };
        text(b"tsng", title, &mut o);
        for (tag, v) in [
            (b"tart", &t.artist),
            (b"talb", &t.album),
            (b"tgen", &t.genre),
            (b"tcom", &t.comment),
        ] {
            if !v.is_empty() {
                text(tag, v, &mut o);
            }
        }
        if let Some(k) = t.key {
            text(b"tkey", &k.format(KeyNotation::Classic), &mut o);
        }
        if let Some(bpm) = t.bpm.or(et.beat_markers.first().map(|m| m.bpm)) {
            text(b"tbpm", &format!("{bpm:.2}"), &mut o);
        }
        if let Some(y) = t.year {
            text(b"ttyr", &y.to_string(), &mut o);
        }
        let added = if t.date_added > 0 { t.date_added } else { now };
        let added = u32::try_from(added).unwrap_or(0);
        field(b"uadd", &added.to_be_bytes(), &mut o);
        text(b"tadd", &added.to_string(), &mut o);
        let locked = (bpm_lock || t.bpm_locked) && !et.beat_markers.is_empty();
        field(b"bbgl", &[u8::from(locked)], &mut o);
        field(b"otrk", &o, &mut out);
    }
    out
}

fn crate_file(set: &ExportSet, tracks: &[usize]) -> Vec<u8> {
    let mut out = Vec::new();
    text(b"vrsn", "1.0/Serato ScratchLive Crate", &mut out);
    let mut sort = Vec::new();
    text(b"tvcn", "song", &mut sort);
    field(b"brev", &[0], &mut sort);
    field(b"osrt", &sort, &mut out);
    for col in ["song", "artist", "bpm", "key", "album", "length"] {
        let mut c = Vec::new();
        text(b"tvcn", col, &mut c);
        text(b"tvcw", "0", &mut c);
        field(b"ovct", &c, &mut out);
    }
    for &i in tracks {
        let mut o = Vec::new();
        text(b"ptrk", &drive_path(&set.tracks[i]), &mut o);
        field(b"otrk", &o, &mut out);
    }
    out
}

/// Crate name component: no `%%` (Serato's hierarchy separator), safe as a file name.
fn crate_component(name: &str) -> String {
    let mut n = name.trim().to_string();
    while n.contains("%%") {
        n = n.replace("%%", "%");
    }
    if n.is_empty() {
        n = "Unnamed".into();
    }
    sanitize_component(&n)
}

fn write_crates(
    set: &ExportSet,
    nodes: &[ImportedNode],
    prefix: &str,
    dir: &Path,
    taken: &mut HashSet<String>,
    written: &mut Vec<String>,
) -> Result<()> {
    for n in nodes {
        let base = format!("{prefix}{}", crate_component(&n.name));
        let mut name = base.clone();
        let mut k = 1;
        while !taken.insert(name.to_lowercase()) {
            k += 1;
            name = format!("{base} ({k})");
        }
        // Folders become crates too (Serato has no folders); they hold no tracks themselves.
        let tracks: &[usize] = if n.kind == NodeKind::Folder {
            &[]
        } else {
            &n.tracks
        };
        let file = format!("{name}.crate");
        super::write_atomic(&dir.join(&file), |w| w.write_all(&crate_file(set, tracks)))?;
        written.push(file);
        write_crates(set, &n.children, &format!("{name}%%"), dir, taken, written)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Tag contents.

/// Serato hot-cue colours: (stored in the tag, shown by Serato DJ Pro).
const CUE_COLORS: [(u32, u32); 18] = [
    (0xCC0000, 0xC02626),
    (0xCC4400, 0xDB4E27),
    (0xCC8800, 0xF8821A),
    (0xCCCC00, 0xFAC313),
    (0x88CC00, 0x4EB648),
    (0x44CC00, 0x006838),
    (0x00CC00, 0x1FAD26),
    (0x00CC44, 0x8DC63F),
    (0x00CC88, 0x2B3673),
    (0x00CCCC, 0x1DBEBD),
    (0x0088CC, 0x0F88CA),
    (0x0044CC, 0x16308B),
    (0x0000CC, 0x173BA2),
    (0x4400CC, 0x5C3F97),
    (0x8800CC, 0x6823B6),
    (0xCC00CC, 0xCE359E),
    (0xCC0088, 0xDC1D49),
    (0xCC0044, 0xC71136),
];
/// Serato's default colours of pads 1–8 (stored values).
const PAD_COLORS: [u32; 8] = [
    0xCC0000, 0xCC8800, 0x0000CC, 0xCCCC00, 0x00CC00, 0xCC00CC, 0x00CCCC, 0x8800CC,
];
/// Saved loops always have this colour in Serato.
const LOOP_COLOR: u32 = 0x27AAE1;
const NO_TRACK_COLOR: u32 = 0xFFFFFF;

fn cue_color(rgb: Option<u32>, slot: u8) -> u32 {
    match rgb {
        Some(c) => {
            let shown: Vec<u32> = CUE_COLORS.iter().map(|p| p.1).collect();
            CUE_COLORS[usize::from(super::anlz::nearest(&shown, c)) - 1].0
        }
        None => PAD_COLORS[usize::from(slot % 8)],
    }
}

/// Serato stores the colour of its picker; the library shows it minus 0x666666.
fn track_color(rgb: Option<u32>) -> u32 {
    match rgb {
        None => NO_TRACK_COLOR,
        Some(0x090909) => 0x999999,
        Some(0x333333) => 0x000000,
        Some(c) => {
            let c = c & 0xFF_FFFF;
            let c = if c == 0x999999 || c == 0x99999A {
                c + 1
            } else {
                c
            };
            if c < 0x99999A {
                c + 0x666666
            } else {
                c - 0x99999A
            }
        }
    }
}

/// Serato positions of MP3 files include the decoder/encoder delay that other programs trim
/// (Mixxx measured +26 ms at 44.1 kHz and +24 ms at 48 kHz).
fn mp3_shift_ms(sample_rate: Option<u32>) -> f64 {
    match sample_rate {
        Some(48_000) => 24.0,
        Some(44_100) | None => 26.0,
        Some(r) => 1105.0 / f64::from(r) * 1000.0 + 1.0,
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SCue {
    index: u8,
    ms: u32,
    color: u32,
    label: String,
}

#[derive(Debug, Clone, PartialEq)]
struct SLoop {
    index: u8,
    start_ms: u32,
    end_ms: u32,
    label: String,
}

/// Hot cues keep their pad; memory cues fill free pads; loops go to Serato's 8 saved loops.
/// Load cue and fades have no Serato equivalent.
fn split_cues(cues: &[Cue], shift_ms: f64) -> (Vec<SCue>, Vec<SLoop>) {
    let ms = |s: f64| {
        (s * 1000.0 + shift_ms)
            .round()
            .clamp(0.0, f64::from(u32::MAX)) as u32
    };
    let mut hot: Vec<SCue> = Vec::new();
    let mut loops: Vec<SLoop> = Vec::new();
    let mut used = [false; HOT_CUE_SLOTS as usize];
    let mut placed = vec![false; cues.len()];
    for (i, c) in cues.iter().enumerate() {
        if c.kind == CueKind::HotCue
            && let Some(s) = c
                .slot
                .filter(|&s| s < HOT_CUE_SLOTS && !used[usize::from(s)])
        {
            used[usize::from(s)] = true;
            placed[i] = true;
            hot.push(SCue {
                index: s,
                ms: ms(c.start_sec),
                color: cue_color(c.color, s),
                label: c.label.clone(),
            });
        }
    }
    // Memory cues (and hot cues whose pad was taken) fill the free pads.
    for (i, c) in cues.iter().enumerate() {
        let wanted = c.kind == CueKind::Memory || (c.kind == CueKind::HotCue && !placed[i]);
        if !wanted {
            continue;
        }
        if let Some(s) = used.iter().position(|u| !u) {
            used[s] = true;
            let s = s as u8;
            hot.push(SCue {
                index: s,
                ms: ms(c.start_sec),
                color: cue_color(c.color, s),
                label: c.label.clone(),
            });
        }
    }
    let mut lused = [false; LOOP_SLOTS as usize];
    let mut ordered: Vec<&Cue> = cues
        .iter()
        .filter(|c| c.kind == CueKind::Loop && c.length_sec > 0.0)
        .collect();
    ordered.sort_by_key(|c| c.slot.is_none()); // loops with a pad first keep their number
    for c in ordered {
        let idx = c
            .slot
            .filter(|&s| s < LOOP_SLOTS && !lused[usize::from(s)])
            .map(usize::from)
            .or_else(|| lused.iter().position(|u| !u));
        if let Some(i) = idx {
            lused[i] = true;
            loops.push(SLoop {
                index: i as u8,
                start_ms: ms(c.start_sec),
                end_ms: ms(c.start_sec + c.length_sec),
                label: c.label.clone(),
            });
        }
    }
    hot.sort_by_key(|c| c.index);
    loops.sort_by_key(|l| l.index);
    (hot, loops)
}

/// Descriptions of cues that do not fit into Serato's 8 pads / 8 loops.
fn dropped_cues(cues: &[Cue]) -> Vec<String> {
    let (hot, loops) = split_cues(cues, 0.0);
    let n_hot = cues
        .iter()
        .filter(|c| matches!(c.kind, CueKind::HotCue | CueKind::Memory))
        .count();
    let n_loops = cues
        .iter()
        .filter(|c| c.kind == CueKind::Loop && c.length_sec > 0.0)
        .count();
    let mut out = Vec::new();
    if n_hot > hot.len() {
        out.push(format!(
            "{} cue(s) do not fit on Serato's 8 pads",
            n_hot - hot.len()
        ));
    }
    if n_loops > loops.len() {
        out.push(format!(
            "{} loop(s) do not fit into Serato's 8 saved loops",
            n_loops - loops.len()
        ));
    }
    out
}

struct Content {
    cues: Vec<SCue>,
    loops: Vec<SLoop>,
    track_color: u32,
    bpm_lock: bool,
    /// (position s, bpm) after moving every marker onto a downbeat.
    grid: Vec<(f64, f64)>,
}

fn content(et: &ExportTrack, bpm_lock: bool) -> Content {
    let shift = if is_mp3(&et.track.path) {
        mp3_shift_ms(et.track.samplerate)
    } else {
        0.0
    };
    let (cues, loops) = split_cues(&et.cues, shift);
    let grid = grid(&et.beat_markers, shift / 1000.0);
    Content {
        cues,
        loops,
        track_color: track_color(et.track.color),
        bpm_lock: (bpm_lock || et.track.bpm_locked) && !grid.is_empty(),
        grid,
    }
}

fn is_mp3(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, e)| e.eq_ignore_ascii_case("mp3"))
}

/// Serato draws bar lines from each grid marker, so markers are moved forward to their next
/// downbeat.
fn grid(markers: &[BeatMarker], shift_sec: f64) -> Vec<(f64, f64)> {
    let ms = beatgrid::non_negative(markers);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (i, m) in ms.iter().enumerate() {
        if m.bpm <= 0.0 {
            continue;
        }
        let beats = (5 - u32::from(m.beat_in_bar.clamp(1, 4))) % 4;
        let pos = m.position_sec + f64::from(beats) * 60.0 / m.bpm;
        if ms.get(i + 1).is_some_and(|n| pos >= n.position_sec) {
            continue;
        }
        out.push((pos + shift_sec, m.bpm));
    }
    out
}

fn serato32(v: u32) -> [u8; 4] {
    let (a, b, c) = ((v >> 16) as u8, (v >> 8) as u8, v as u8);
    [
        a >> 5,
        ((b >> 6) | (a << 2)) & 0x7F,
        ((c >> 7) | (b << 1)) & 0x7F,
        c & 0x7F,
    ]
}

fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// `Serato Markers2` payload before base64: `01 01`, entries, `00`.
fn markers2(c: &Content) -> Vec<u8> {
    fn entry(name: &str, data: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
    }
    let mut out = vec![1, 1];
    let mut d = vec![0];
    d.extend_from_slice(&rgb(c.track_color));
    entry("COLOR", &d, &mut out);
    for cue in &c.cues {
        let mut d = vec![0, cue.index];
        d.extend_from_slice(&cue.ms.to_be_bytes());
        d.push(0);
        d.extend_from_slice(&rgb(cue.color));
        d.extend_from_slice(&[0, 0]);
        d.extend_from_slice(cue.label.as_bytes());
        d.push(0);
        entry("CUE", &d, &mut out);
    }
    for l in &c.loops {
        let mut d = vec![0, l.index];
        d.extend_from_slice(&l.start_ms.to_be_bytes());
        d.extend_from_slice(&l.end_ms.to_be_bytes());
        d.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0]);
        d.extend_from_slice(&rgb(LOOP_COLOR));
        d.extend_from_slice(&[0, 0]); // unknown, locked = false
        d.extend_from_slice(l.label.as_bytes());
        d.push(0);
        entry("LOOP", &d, &mut out);
    }
    entry("BPMLOCK", &[u8::from(c.bpm_lock)], &mut out);
    out.push(0);
    out
}

/// One of the 14 fixed entries of `Serato Markers_` (5 cues, 9 loops).
struct OldEntry {
    start: Option<u32>,
    end: Option<u32>,
    color: u32,
    kind: u8,
}

fn old_entries(c: &Content) -> Vec<OldEntry> {
    let mut v = Vec::with_capacity(14);
    for i in 0..5u8 {
        v.push(match c.cues.iter().find(|q| q.index == i) {
            Some(q) => OldEntry {
                start: Some(q.ms),
                end: None,
                color: q.color,
                kind: 1,
            },
            None => OldEntry {
                start: None,
                end: None,
                color: 0,
                kind: 0,
            },
        });
    }
    for i in 0..9u8 {
        v.push(match c.loops.iter().find(|l| l.index == i) {
            Some(l) => OldEntry {
                start: Some(l.start_ms),
                end: Some(l.end_ms),
                color: LOOP_COLOR,
                kind: 3,
            },
            None => OldEntry {
                start: None,
                end: None,
                color: 0,
                kind: 3,
            },
        });
    }
    v
}

/// `Serato Markers_` as stored in ID3 (positions and colours in the 7-bit "serato32" format).
fn markers_id3(c: &Content) -> Vec<u8> {
    let mut out = vec![0x02, 0x05, 0, 0, 0, 14];
    for e in old_entries(c) {
        for p in [e.start, e.end] {
            match p {
                Some(ms) => {
                    out.push(0);
                    out.extend_from_slice(&serato32(ms));
                }
                None => out.extend_from_slice(&[0x7F; 5]),
            }
        }
        out.extend_from_slice(&[0, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F]);
        out.extend_from_slice(&serato32(e.color));
        out.extend_from_slice(&[e.kind, 0]);
    }
    out.extend_from_slice(&serato32(c.track_color));
    out
}

/// `Serato Markers_` as stored in MP4 (plain integers, unset = `FF FF FF FF`).
fn markers_mp4(c: &Content) -> Vec<u8> {
    let mut out = vec![0x02, 0x05, 0, 0, 0, 14];
    for e in old_entries(c) {
        out.extend_from_slice(&e.start.unwrap_or(u32::MAX).to_be_bytes());
        out.extend_from_slice(&e.end.unwrap_or(u32::MAX).to_be_bytes());
        out.extend_from_slice(&[0, 0xFF, 0xFF, 0xFF, 0xFF, 0]);
        out.extend_from_slice(&rgb(e.color));
        out.extend_from_slice(&[e.kind, 0]);
    }
    out.push(0);
    out.extend_from_slice(&rgb(c.track_color));
    out
}

/// `Serato BeatGrid`: `01 00`, count, non-terminal markers (position, beats to the next),
/// terminal marker (position, bpm), one footer byte.
fn beatgrid(c: &Content) -> Option<Vec<u8>> {
    let (last, rest) = c.grid.split_last()?;
    let mut out = vec![1, 0];
    out.extend_from_slice(&(c.grid.len() as u32).to_be_bytes());
    for (i, (pos, bpm)) in rest.iter().enumerate() {
        let next = c.grid[i + 1].0;
        let beats = ((next - pos) * bpm / 60.0).round().max(1.0) as u32;
        out.extend_from_slice(&(*pos as f32).to_be_bytes());
        out.extend_from_slice(&beats.to_be_bytes());
    }
    out.extend_from_slice(&(last.0 as f32).to_be_bytes());
    out.extend_from_slice(&(last.1 as f32).to_be_bytes());
    out.push(0);
    Some(out)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=chunk.len() {
            s.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    s
}

/// Base64 without padding, a line feed after every 72 characters. `chop`: Serato drops the
/// last character of a block that would need padding (it only holds the terminating zero).
fn b64_lines(data: &[u8], chop: bool) -> String {
    let mut out = String::new();
    for (i, block) in data.chunks(54).enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out += &b64(block);
        if chop && block.len() % 3 != 0 {
            out.pop();
        }
    }
    out
}

/// Minimum size Serato reserves for `Serato Markers2`.
const MARKERS2_MIN: usize = 470;

fn pad(mut v: Vec<u8>) -> Vec<u8> {
    let size = (v.len() + 1).max(MARKERS2_MIN);
    v.resize(size, 0);
    v
}

/// `application/octet-stream\0\0<name>\0` – the GEOB header, also used inside MP4/FLAC values.
fn geob_prefix(name: &str) -> Vec<u8> {
    let mut v = b"application/octet-stream\0\0".to_vec();
    v.extend_from_slice(name.as_bytes());
    v.push(0);
    v
}

/// The three values for MP4 atoms / FLAC comments: markersv2, markers (MP4 only), beatgrid.
fn encoded_values(c: &Content) -> (String, String, Option<String>) {
    let mut m2 = geob_prefix("Serato Markers2");
    m2.extend_from_slice(&[1, 1]);
    m2.extend_from_slice(b64_lines(&markers2(c), true).as_bytes());
    let m2 = b64_lines(&pad(m2), false);
    let mut m1 = geob_prefix("Serato Markers_");
    m1.extend_from_slice(&markers_mp4(c));
    let m1 = b64_lines(&m1, false) + "A";
    let bg = beatgrid(c).map(|g| {
        let mut v = geob_prefix("Serato BeatGrid");
        v.extend_from_slice(&g);
        b64_lines(&v, false) + "A"
    });
    (m2, m1, bg)
}

// ---------------------------------------------------------------------------------------------
// Writing into the files.

#[derive(Debug)]
enum TagError {
    Unsupported(String),
    Other(String),
}

impl<E: std::fmt::Display> From<E> for TagError {
    fn from(e: E) -> Self {
        TagError::Other(e.to_string())
    }
}

const GEOB_NAMES: [&str; 3] = ["Serato Markers2", "Serato Markers_", "Serato BeatGrid"];

fn write_tags(file: &Path, et: &ExportTrack, bpm_lock: bool) -> std::result::Result<(), TagError> {
    let c = content(et, bpm_lock);
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let parse = ParseOptions::new().read_properties(false);
    let mut f = fs::File::open(file)?;
    match ext.as_str() {
        "mp3" => {
            let mut mp3 = MpegFile::read_from(&mut f, parse)?;
            drop(f);
            let mut tag = mp3.remove_id3v2().unwrap_or_default();
            let v23 = put_geobs(&mut tag, &c);
            mp3.set_id3v2(tag);
            mp3.save_to_path(file, WriteOptions::default().use_id3v23(v23))?;
        }
        "aif" | "aiff" => {
            let mut aiff = AiffFile::read_from(&mut f, parse)?;
            drop(f);
            let mut tag = aiff.remove_id3v2().unwrap_or_default();
            let v23 = put_geobs(&mut tag, &c);
            aiff.set_id3v2(tag);
            aiff.save_to_path(file, WriteOptions::default().use_id3v23(v23))?;
        }
        "m4a" | "mp4" | "aac" | "alac" => {
            let mut mp4 = Mp4File::read_from(&mut f, parse)?;
            drop(f);
            let mut ilst = mp4.remove_ilst().unwrap_or_else(Ilst::default);
            let (m2, m1, bg) = encoded_values(&c);
            let atom = |name: &'static str, v: String| {
                Atom::new(
                    AtomIdent::Freeform {
                        mean: Cow::Borrowed("com.serato.dj"),
                        name: Cow::Borrowed(name),
                    },
                    AtomData::UTF8(v),
                )
            };
            ilst.replace_atom(atom("markersv2", m2));
            ilst.replace_atom(atom("markers", m1));
            if let Some(bg) = bg {
                ilst.replace_atom(atom("beatgrid", bg));
            }
            mp4.set_ilst(ilst);
            mp4.save_to_path(file, WriteOptions::default())?;
        }
        "flac" => {
            let mut flac = FlacFile::read_from(&mut f, parse)?;
            drop(f);
            let mut vc = flac
                .remove_vorbis_comments()
                .unwrap_or_else(VorbisComments::default);
            let (mut m2, _, bg) = encoded_values(&c);
            // Serato ends the FLAC value with an arbitrary character; Mixxx uses 'A'.
            m2.pop();
            m2.push('A');
            vc.insert("SERATO_MARKERS_V2".into(), m2);
            if let Some(bg) = bg {
                vc.insert("SERATO_BEATGRID".into(), bg);
            }
            flac.set_vorbis_comments(vc);
            flac.save_to_path(file, WriteOptions::default())?;
        }
        _ => return Err(TagError::Unsupported(ext)),
    }
    Ok(())
}

/// Replaces OpenCrate's three GEOB frames; returns whether the tag was ID3v2.3 (kept as such).
fn put_geobs(tag: &mut Id3v2Tag, c: &Content) -> bool {
    tag.retain(|f| !is_serato_geob(f));
    let mut m2 = vec![1, 1];
    m2.extend_from_slice(b64_lines(&markers2(c), true).as_bytes());
    let mut values = vec![(GEOB_NAMES[0], pad(m2)), (GEOB_NAMES[1], markers_id3(c))];
    if let Some(bg) = beatgrid(c) {
        values.push((GEOB_NAMES[2], bg));
    }
    for (name, data) in values {
        let mut body = vec![0]; // ISO-8859-1
        body.extend_from_slice(&geob_prefix(name));
        body.extend_from_slice(&data);
        tag.insert(Frame::Binary(BinaryFrame::new(
            FrameId::Valid(Cow::Borrowed("GEOB")),
            body,
        )));
    }
    tag.original_version() == Id3v2Version::V3
}

fn is_serato_geob(f: &Frame<'_>) -> bool {
    if f.id_str() != "GEOB" {
        return false;
    }
    let Frame::Binary(b) = f else {
        return false;
    };
    GeneralEncapsulatedObject::parse(&b.data, FrameFlags::default())
        .ok()
        .and_then(|g| g.descriptor)
        .is_some_and(|d| GEOB_NAMES.contains(&d.as_str()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn serato32_matches_the_documented_examples() {
        assert_eq!(serato32(0x0000CC), [0x00, 0x00, 0x01, 0x4C]);
        assert_eq!(serato32(0xCC8800), [0x06, 0x32, 0x10, 0x00]);
        assert_eq!(serato32(0xFFFFFF), [0x07, 0x7F, 0x7F, 0x7F]);
    }

    #[test]
    fn base64_follows_serato() {
        assert_eq!(b64(b"Man"), "TWFu");
        assert_eq!(b64(b"Ma"), "TWE");
        assert_eq!(b64(b"M"), "TQ");
        // Serato's quirk: the char that only encodes the trailing zero is dropped.
        assert_eq!(b64_lines(&[1, 1, 0, 0], true), "AQEAA");
        let long = b64_lines(&[0u8; 120], false);
        assert_eq!(long.lines().map(str::len).collect::<Vec<_>>(), [72, 72, 16]);
    }

    #[test]
    fn colours_are_converted() {
        assert_eq!(track_color(None), 0xFFFFFF);
        assert_eq!(track_color(Some(0x993333)), 0xFF9999);
        assert_eq!(track_color(Some(0x333399)), 0x9999FF);
        assert_eq!(cue_color(Some(0xC02626), 0), 0xCC0000);
        assert_eq!(cue_color(Some(0x1FAD26), 0), 0x00CC00);
        assert_eq!(cue_color(None, 2), 0x0000CC);
    }

    #[test]
    fn cues_are_mapped_to_pads_and_loops() {
        let cues = vec![
            Cue::hot_cue(2, 1.0).with_label("Drop"),
            Cue::memory(5.0),
            Cue::looped(Some(1), 10.0, 2.0),
            Cue::looped(None, 20.0, 4.0),
            Cue {
                kind: CueKind::Load,
                ..Cue::memory(0.5)
            },
        ];
        let (hot, loops) = split_cues(&cues, 0.0);
        assert_eq!(
            hot.iter().map(|c| (c.index, c.ms)).collect::<Vec<_>>(),
            [(0, 5000), (2, 1000)]
        );
        assert_eq!(hot[1].label, "Drop");
        assert_eq!(
            loops
                .iter()
                .map(|l| (l.index, l.start_ms, l.end_ms))
                .collect::<Vec<_>>(),
            [(0, 20000, 24000), (1, 10000, 12000)]
        );
        assert!(dropped_cues(&cues).is_empty());
        let many: Vec<Cue> = (0..10).map(|i| Cue::memory(f64::from(i))).collect();
        assert_eq!(dropped_cues(&many).len(), 1);
    }

    #[test]
    fn grid_starts_on_a_downbeat() {
        let m = BeatMarker {
            position_sec: 0.5,
            bpm: 120.0,
            beat_in_bar: 2,
        };
        let g = grid(&[m], 0.0);
        assert_eq!(g.len(), 1);
        assert!((g[0].0 - 2.0).abs() < 1e-9, "three beats later");
        let c = Content {
            cues: vec![],
            loops: vec![],
            track_color: NO_TRACK_COLOR,
            bpm_lock: true,
            grid: vec![(0.5, 120.0), (10.5, 128.0)],
        };
        let bg = beatgrid(&c).unwrap();
        assert_eq!(&bg[..6], &[1, 0, 0, 0, 0, 2]);
        assert_eq!(u32::from_be_bytes(bg[10..14].try_into().unwrap()), 20);
        assert_eq!(f32::from_be_bytes(bg[18..22].try_into().unwrap()), 128.0);
        assert_eq!(bg.len(), 6 + 16 + 1);
    }

    /// Decoder for the tests (same rules as Mixxx/serato-tags): returns cue entries
    /// `(index, ms, rgb, label)`, loop entries `(index, start, end)` and the BPM lock.
    pub(crate) type Parsed = (Vec<(u8, u32, u32, String)>, Vec<(u8, u32, u32)>, bool);

    pub(crate) fn b64_decode(s: &str) -> Vec<u8> {
        let mut bits = 0u32;
        let mut n = 0;
        let mut out = Vec::new();
        for ch in s.bytes().filter(|b| !b"\n\0=".contains(b)) {
            let v = B64.iter().position(|&x| x == ch).expect("base64") as u32;
            bits = (bits << 6) | v;
            n += 6;
            if n >= 8 {
                n -= 8;
                out.push((bits >> n) as u8);
            }
        }
        out
    }

    pub(crate) fn parse_markers2_payload(b64: &[u8]) -> Parsed {
        let end = b64.iter().position(|&b| b == 0).unwrap_or(b64.len());
        let mut s = String::from_utf8(b64[..end].to_vec()).unwrap();
        if s.replace('\n', "").len() % 4 == 1 {
            s.push('A');
        }
        let d = b64_decode(&s);
        assert_eq!(&d[..2], &[1, 1]);
        let (mut cues, mut loops, mut lock) = (vec![], vec![], false);
        let mut p = 2;
        while p < d.len() && d[p] != 0 {
            let z = p + d[p..].iter().position(|&b| b == 0).unwrap();
            let name = std::str::from_utf8(&d[p..z]).unwrap().to_string();
            let len = u32::from_be_bytes(d[z + 1..z + 5].try_into().unwrap()) as usize;
            let e = &d[z + 5..z + 5 + len];
            match name.as_str() {
                "CUE" => {
                    let ms = u32::from_be_bytes(e[2..6].try_into().unwrap());
                    let rgb = u32::from_be_bytes([0, e[7], e[8], e[9]]);
                    let label = String::from_utf8(e[12..e.len() - 1].to_vec()).unwrap();
                    cues.push((e[1], ms, rgb, label));
                }
                "LOOP" => loops.push((
                    e[1],
                    u32::from_be_bytes(e[2..6].try_into().unwrap()),
                    u32::from_be_bytes(e[6..10].try_into().unwrap()),
                )),
                "BPMLOCK" => lock = e[0] == 1,
                _ => {}
            }
            p = z + 5 + len;
        }
        (cues, loops, lock)
    }

    #[test]
    fn markers2_round_trip() {
        let c = Content {
            cues: vec![SCue {
                index: 3,
                ms: 123_456,
                color: 0xCC8800,
                label: "Intro".into(),
            }],
            loops: vec![SLoop {
                index: 0,
                start_ms: 1000,
                end_ms: 3000,
                label: String::new(),
            }],
            track_color: 0xFF99FF,
            bpm_lock: true,
            grid: vec![],
        };
        let mut id3 = vec![1, 1];
        id3.extend_from_slice(b64_lines(&markers2(&c), true).as_bytes());
        let id3 = pad(id3);
        assert_eq!(id3.len(), 470);
        let (cues, loops, lock) = parse_markers2_payload(&id3[2..]);
        assert_eq!(cues, [(3, 123_456, 0xCC8800, "Intro".to_string())]);
        assert_eq!(loops, [(0, 1000, 3000)]);
        assert!(lock);
        // MP4/FLAC: base64 of the GEOB-like block.
        let (m2, m1, _) = encoded_values(&c);
        let outer = b64_decode(&m2);
        let prefix = geob_prefix("Serato Markers2");
        assert_eq!(&outer[..prefix.len()], &prefix[..]);
        assert_eq!(
            parse_markers2_payload(&outer[prefix.len() + 2..]).0.len(),
            1
        );
        let old = b64_decode(&m1[..m1.len() - 1]);
        assert_eq!(
            old.len(),
            geob_prefix("Serato Markers_").len() + 6 + 14 * 19 + 4
        );
    }

    #[test]
    fn markers_id3_has_the_fixed_layout() {
        let c = Content {
            cues: vec![SCue {
                index: 0,
                ms: 0,
                color: 0xCC0000,
                label: String::new(),
            }],
            loops: vec![],
            track_color: NO_TRACK_COLOR,
            bpm_lock: false,
            grid: vec![],
        };
        let m = markers_id3(&c);
        assert_eq!(m.len(), 6 + 14 * 22 + 4);
        // First entry matches the serato-tags sample: cue at 0 ms, colour #CC0000.
        assert_eq!(
            &m[6..28],
            &[
                0x00, 0x00, 0x00, 0x00, 0x00, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x00, 0x7F, 0x7F, 0x7F,
                0x7F, 0x7F, 0x06, 0x30, 0x00, 0x00, 0x01, 0x00
            ]
        );
        // Unset loop entry, footer = no colour.
        assert_eq!(m[6 + 13 * 22 + 20], 3);
        assert_eq!(&m[m.len() - 4..], &[0x07, 0x7F, 0x7F, 0x7F]);
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! Traktor importer (`collection.nml` and exported `.nml` files, NML VERSION 19/20).
//!
//! Sources: Mixxx `src/library/traktor/traktorfeature.cpp` (locations, INFO fields, playlist keys),
//! dj-data-converter `src/converter/traktor/cue.clj` (CUE_V2 types, milliseconds),
//! traktor-nml-utils test fixtures (real Traktor Pro 4 files: key numbering, GRID, COLOR).
//! Details: `docs/FORMATS.md`.

use std::collections::{HashMap, HashSet};
use std::io::BufRead;
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use super::util::{
    Warning, WarningKind, parse_datetime, parse_track_no, parse_year, read_utf8_lossy,
};
use super::{ImportedLibrary, ImportedNode, ImportedTrack};
use crate::key::Key;
use crate::model::{BeatMarker, Cue, CueKind, HOT_CUE_SLOTS, NodeKind, Track};
use crate::{Error, Result};

/// Traktor's path separator inside `DIR` and playlist keys.
pub const SEP: &str = "/:";

/// `CUE_V2 TYPE`
mod cue_type {
    pub const CUE: i64 = 0;
    pub const FADE_IN: i64 = 1;
    pub const FADE_OUT: i64 = 2;
    pub const LOAD: i64 = 3;
    pub const GRID: i64 = 4;
    pub const LOOP: i64 = 5;
}

/// Name Traktor gives unnamed cues.
const UNNAMED: &str = "n.n.";

pub fn read(path: &Path) -> Result<ImportedLibrary> {
    let file = std::fs::File::open(path)?;
    let mut lib = parse(std::io::BufReader::new(file))?;
    lib.check_files();
    Ok(lib)
}

/// Local path from LOCATION attributes, the way Traktor resolves it on its own OS:
/// Windows `VOLUME="E:"` → `E:/Music/a.mp3`; macOS volume name → `/Volumes/<name>/…`.
pub fn location_to_path(volume: &str, dir: &str, file: &str) -> String {
    let dir = dir.replace(SEP, "/");
    let dir = if dir.ends_with('/') {
        dir
    } else {
        format!("{dir}/")
    };
    let dir = if dir.starts_with('/') {
        dir
    } else {
        format!("/{dir}")
    };
    let b = volume.as_bytes();
    if volume.is_empty() {
        format!("{dir}{file}")
    } else if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        format!("{volume}{dir}{file}")
    } else {
        format!("/Volumes/{volume}{dir}{file}")
    }
}

#[derive(Default)]
struct Entry {
    track: Track,
    volume: String,
    dir: String,
    file: String,
    tempo_bpm: Option<f64>,
    cues: Vec<RawCue>,
}

struct RawCue {
    kind: i64,
    start_ms: f64,
    len_ms: f64,
    hotcue: i64,
    name: String,
    color: Option<u32>,
    grid_bpm: Option<f64>,
}

struct OpenNode {
    node: ImportedNode,
    /// The invisible `$ROOT` folder or a smartlist we do not keep.
    skip: bool,
}

fn attrs(e: &BytesStart<'_>) -> HashMap<String, String> {
    e.attributes()
        .flatten()
        .map(|a| {
            let key = a.key.as_ref().to_owned();
            let value = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .unwrap_or_else(|_| a.value.clone().into_owned());
            (key, value)
        })
        .collect()
}

fn num(a: &HashMap<String, String>, k: &str) -> Option<f64> {
    a.get(k)?
        .trim()
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
}

fn int(a: &HashMap<String, String>, k: &str) -> Option<i64> {
    let s = a.get(k)?.trim();
    s.parse()
        .ok()
        .or_else(|| s.parse::<f64>().ok().map(|f| f as i64))
}

fn text(a: &HashMap<String, String>, k: &str) -> String {
    a.get(k).cloned().unwrap_or_default()
}

fn hex_color(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim().trim_start_matches('#'), 16)
        .ok()
        .map(|c| c & 0xFF_FFFF)
}

pub fn parse<R: BufRead>(input: R) -> Result<ImportedLibrary> {
    let xml = read_utf8_lossy(input)?;
    let mut reader = Reader::from_reader(xml.as_bytes());
    let mut buf = Vec::new();
    let mut out = ImportedLibrary {
        app: "traktor",
        ..Default::default()
    };
    let mut seen_root = false;
    let mut in_collection = false;
    let mut in_playlists = false;
    let mut entry: Option<Entry> = None;
    let mut index_of_key: HashMap<String, usize> = HashMap::new();
    let mut stack: Vec<OpenNode> = Vec::new();
    let mut in_playlist_entry = false;

    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .map_err(|e| Error::Invalid(format!("NML: {e}")))?;
        let (e, is_empty) = match &ev {
            Event::Start(e) => (Some(e.clone()), false),
            Event::Empty(e) => (Some(e.clone()), true),
            Event::End(end) => {
                match end.name().as_ref() {
                    "COLLECTION" => in_collection = false,
                    "PLAYLISTS" => in_playlists = false,
                    "ENTRY" if in_collection => {
                        if let Some(en) = entry.take() {
                            finish_entry(en, &mut out, &mut index_of_key);
                        }
                    }
                    "ENTRY" => in_playlist_entry = false,
                    "NODE" if in_playlists => close_node(&mut stack, &mut out.nodes),
                    _ => {}
                }
                buf.clear();
                continue;
            }
            Event::Eof => break,
            _ => {
                buf.clear();
                continue;
            }
        };
        let e = e.expect("start or empty element");
        let a = attrs(&e);
        match e.name().as_ref() {
            "NML" => {
                seen_root = true;
                if let Some(v) = int(&a, "VERSION") {
                    if !(19..=20).contains(&v) {
                        out.warnings.push(Warning::new(
                            WarningKind::InvalidValue,
                            format!("untested NML version {v}"),
                        ));
                    }
                }
            }
            "COLLECTION" => in_collection = !is_empty,
            "PLAYLISTS" => in_playlists = !is_empty,
            "ENTRY" if in_collection => {
                let mut en = Entry::default();
                en.track.title = text(&a, "TITLE");
                en.track.artist = text(&a, "ARTIST");
                en.track.bpm_locked = int(&a, "LOCK") == Some(1);
                if is_empty {
                    finish_entry(en, &mut out, &mut index_of_key);
                } else {
                    entry = Some(en);
                }
            }
            "ENTRY" if in_playlists => in_playlist_entry = !is_empty,
            "LOCATION" => {
                if let Some(en) = entry.as_mut() {
                    en.volume = text(&a, "VOLUME");
                    en.dir = text(&a, "DIR");
                    en.file = text(&a, "FILE");
                }
            }
            "ALBUM" => {
                if let Some(en) = entry.as_mut() {
                    en.track.album = text(&a, "TITLE");
                    en.track.track_no = a.get("TRACK").and_then(|t| parse_track_no(t));
                }
            }
            "INFO" => {
                if let Some(en) = entry.as_mut() {
                    read_info(&a, &mut en.track);
                }
            }
            "TEMPO" => {
                if let Some(en) = entry.as_mut() {
                    en.tempo_bpm = num(&a, "BPM").filter(|b| *b > 0.0);
                }
            }
            "MUSICAL_KEY" => {
                if let Some(en) = entry.as_mut() {
                    // 0..=11 major C..B, 12..=23 minor – identical to OpenCrate's numbering.
                    if let Some(k) = int(&a, "VALUE").and_then(|v| u8::try_from(v).ok()) {
                        en.track.key = Key::new(k).or(en.track.key);
                    }
                }
            }
            "CUE_V2" => {
                if let Some(en) = entry.as_mut() {
                    en.cues.push(RawCue {
                        kind: int(&a, "TYPE").unwrap_or(cue_type::CUE),
                        start_ms: num(&a, "START").unwrap_or(0.0),
                        len_ms: num(&a, "LEN").unwrap_or(0.0).max(0.0),
                        hotcue: int(&a, "HOTCUE").unwrap_or(-1),
                        name: text(&a, "NAME"),
                        color: a.get("COLOR").and_then(|c| hex_color(c)),
                        grid_bpm: None,
                    });
                }
            }
            "GRID" => {
                if let Some(c) = entry.as_mut().and_then(|en| en.cues.last_mut()) {
                    c.grid_bpm = num(&a, "BPM").filter(|b| *b > 0.0);
                }
            }
            "NODE" if in_playlists => {
                let kind = text(&a, "TYPE");
                let name = text(&a, "NAME");
                // The invisible top-level folder; its children become top-level nodes.
                let root = stack.is_empty() && name == "$ROOT";
                let (node, skip) = match kind.as_str() {
                    "FOLDER" => (ImportedNode::folder(name, Vec::new()), root),
                    "PLAYLIST" => (
                        ImportedNode::list(name, NodeKind::Playlist, Vec::new()),
                        false,
                    ),
                    other => {
                        out.warnings.push(Warning::new(
                            WarningKind::Skipped,
                            format!("Traktor {} node \"{name}\" skipped", other.to_lowercase()),
                        ));
                        (ImportedNode::folder(name, Vec::new()), true)
                    }
                };
                stack.push(OpenNode { node, skip });
                if is_empty {
                    close_node(&mut stack, &mut out.nodes);
                }
            }
            "PRIMARYKEY" if in_playlist_entry && text(&a, "TYPE") == "TRACK" => {
                let key = text(&a, "KEY");
                match (index_of_key.get(&key), stack.last_mut()) {
                    (Some(&i), Some(open)) if open.node.kind == NodeKind::Playlist => {
                        open.node.tracks.push(i);
                    }
                    (None, Some(_)) => out.warnings.push(Warning::new(
                        WarningKind::Skipped,
                        format!("playlist entry not in collection: {key}"),
                    )),
                    _ => {}
                }
            }
            _ => {}
        }
        buf.clear();
    }
    if !seen_root {
        return Err(Error::Invalid("not a Traktor NML file".into()));
    }
    Ok(out)
}

fn close_node(stack: &mut Vec<OpenNode>, top: &mut Vec<ImportedNode>) {
    let Some(open) = stack.pop() else { return };
    let mut nodes = if open.skip && open.node.kind == NodeKind::Folder {
        // Unwrap `$ROOT` (and dropped smartlists, which have no children) into the parent.
        open.node.children
    } else if open.skip {
        Vec::new()
    } else {
        vec![open.node]
    };
    match stack.last_mut() {
        Some(parent) => parent.node.children.append(&mut nodes),
        None => top.append(&mut nodes),
    }
}

fn read_info(a: &HashMap<String, String>, t: &mut Track) {
    t.genre = text(a, "GENRE");
    t.comment = text(a, "COMMENT");
    // BITRATE is bits per second.
    t.bitrate = int(a, "BITRATE")
        .filter(|b| *b > 0)
        .map(|b| (b / 1000) as u32);
    t.duration_sec = num(a, "PLAYTIME_FLOAT")
        .or_else(|| num(a, "PLAYTIME"))
        .filter(|d| *d > 0.0);
    // RANKING is 0..=255, 51 per star (same mapping as Mixxx's Traktor import).
    t.rating = int(a, "RANKING").map_or(0, |r| ((r.clamp(0, 255) + 25) / 51) as u8);
    t.year = a.get("RELEASE_DATE").and_then(|d| parse_year(d));
    t.date_added = a
        .get("IMPORT_DATE")
        .and_then(|d| parse_datetime(d))
        .unwrap_or(0);
    // Textual key (Open Key like "1m", or classic) – MUSICAL_KEY VALUE overrides it if present.
    if t.key.is_none() {
        t.key = a.get("KEY").and_then(|k| k.parse().ok());
    }
}

fn finish_entry(en: Entry, out: &mut ImportedLibrary, index_of_key: &mut HashMap<String, usize>) {
    let Entry {
        mut track,
        volume,
        dir,
        file,
        tempo_bpm,
        cues: raw,
    } = en;
    if file.is_empty() {
        out.warnings.push(Warning::new(
            WarningKind::Skipped,
            format!(
                "entry without file location: {} - {}",
                track.artist, track.title
            ),
        ));
        return;
    }
    track.path = location_to_path(&volume, &dir, &file);
    track.bpm = tempo_bpm;

    let mut cues = Vec::new();
    let mut grid = Vec::new();
    let mut slots = HashSet::new();
    for c in raw {
        let start_sec = c.start_ms / 1000.0;
        let length_sec = c.len_ms / 1000.0;
        let label = if c.name == UNNAMED {
            String::new()
        } else {
            c.name
        };
        let mut slot = u8::try_from(c.hotcue)
            .ok()
            .filter(|s| *s < HOT_CUE_SLOTS && !slots.contains(s));
        let kind = match c.kind {
            cue_type::GRID => {
                if let Some(bpm) = c.grid_bpm.or(tempo_bpm) {
                    grid.push(BeatMarker::new(start_sec, bpm));
                }
                // A grid marker on a pad is also a hot cue in Traktor.
                match slot {
                    Some(_) => CueKind::HotCue,
                    None => continue,
                }
            }
            cue_type::CUE => {
                if slot.is_some() {
                    CueKind::HotCue
                } else {
                    CueKind::Memory
                }
            }
            cue_type::LOOP if length_sec > 0.0 => CueKind::Loop,
            cue_type::LOOP => {
                if slot.is_some() {
                    CueKind::HotCue
                } else {
                    CueKind::Memory
                }
            }
            cue_type::FADE_IN => CueKind::FadeIn,
            cue_type::FADE_OUT => CueKind::FadeOut,
            cue_type::LOAD => CueKind::Load,
            other => {
                out.warnings.push(Warning::new(
                    WarningKind::UnsupportedCue,
                    format!("{}: Traktor cue type {other} skipped", track.path),
                ));
                continue;
            }
        };
        if !matches!(kind, CueKind::HotCue | CueKind::Loop) {
            // Fade/load markers can sit on pads in Traktor; OpenCrate keeps them off the pads.
            slot = None;
        }
        if let Some(s) = slot {
            slots.insert(s);
        }
        cues.push(Cue {
            id: 0,
            track_id: 0,
            kind,
            slot,
            start_sec,
            length_sec: if kind == CueKind::HotCue || kind == CueKind::Memory {
                0.0
            } else {
                length_sec
            },
            label,
            color: c.color,
        });
    }
    cues.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    grid.sort_by(|a, b| a.position_sec.total_cmp(&b.position_sec));
    grid.dedup_by(|a, b| (a.position_sec - b.position_sec).abs() < 1e-6);
    if track.bpm.is_none() {
        track.bpm = grid.first().map(|m| m.bpm);
    }

    let key = format!("{volume}{dir}{file}");
    index_of_key.insert(key.clone(), out.tracks.len());
    out.tracks.push(ImportedTrack {
        external_id: key,
        track,
        cues,
        beat_markers: grid,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations() {
        assert_eq!(
            location_to_path("E:", "/:Music/:House/:", "a.mp3"),
            "E:/Music/House/a.mp3"
        );
        assert_eq!(
            location_to_path("Macintosh HD", "/:Users/:dj/:Music/:", "b.mp3"),
            "/Volumes/Macintosh HD/Users/dj/Music/b.mp3"
        );
        assert_eq!(
            location_to_path("", "/:home/:dj/:", "c.mp3"),
            "/home/dj/c.mp3"
        );
    }

    #[test]
    fn rejects_non_nml() {
        assert!(parse(&b"<?xml version=\"1.0\"?><foo/>"[..]).is_err());
        assert!(parse(&b"not xml <"[..]).is_err());
    }

    #[test]
    fn colors() {
        assert_eq!(hex_color("#FF8000"), Some(0xFF8000));
        assert_eq!(hex_color("#FFFF8000"), Some(0xFF8000));
        assert_eq!(hex_color("zz"), None);
    }

    #[test]
    fn invalid_utf8_does_not_stop_the_import() {
        let nml = b"\xEF\xBB\xBF<?xml version=\"1.0\"?><NML VERSION=\"20\"><COLLECTION>\
            <ENTRY TITLE=\"Caf\xE9 &amp; Bar\"><LOCATION DIR=\"/:\" FILE=\"a.mp3\" VOLUME=\"\"/></ENTRY>\
            <ENTRY TITLE=\"Next\"><LOCATION DIR=\"/:\" FILE=\"b.mp3\" VOLUME=\"\"/></ENTRY>\
            </COLLECTION></NML>";
        let lib = parse(&nml[..]).unwrap();
        let titles: Vec<_> = lib.tracks.iter().map(|t| t.track.title.as_str()).collect();
        assert_eq!(titles, ["Caf\u{FFFD} & Bar", "Next"]);
    }
}

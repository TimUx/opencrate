// SPDX-License-Identifier: GPL-3.0-or-later
//! Rekordbox XML importer (`DJ_PLAYLISTS Version="1.0.0"`, rekordbox 5/6/7 "Export Collection in
//! xml format").
//!
//! Sources: AlphaTheta "XML file format for playlists sharing" (xml_format_list.pdf),
//! pyrekordbox `rbxml.py` and its rekordbox 6 test fixture. Details: `docs/FORMATS.md`.

use std::collections::{HashMap, HashSet};
use std::io::BufRead;
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use super::util::{
    Warning, WarningKind, file_url_to_path, parse_datetime, parse_track_no, read_utf8_lossy,
};
use super::{ImportedLibrary, ImportedNode, ImportedTrack};
use crate::model::{BeatMarker, Cue, CueKind, HOT_CUE_SLOTS, NodeKind, Track};
use crate::{Error, Result};

/// `POSITION_MARK Type`
mod mark_type {
    pub const CUE: i64 = 0;
    pub const FADE_IN: i64 = 1;
    pub const FADE_OUT: i64 = 2;
    pub const LOAD: i64 = 3;
    pub const LOOP: i64 = 4;
}

pub fn read(path: &Path) -> Result<ImportedLibrary> {
    let file = std::fs::File::open(path)?;
    let mut lib = parse(std::io::BufReader::new(file))?;
    lib.check_files();
    Ok(lib)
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
    a.get(k)?.trim().parse().ok()
}

fn text(a: &HashMap<String, String>, k: &str) -> String {
    a.get(k).cloned().unwrap_or_default()
}

/// `Colour="0xFF0000"` (also accepts `#FF0000`).
fn colour(s: &str) -> Option<u32> {
    let s = s.trim();
    let hex = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .or_else(|| s.strip_prefix('#'))?;
    u32::from_str_radix(hex, 16).ok().map(|c| c & 0xFF_FFFF)
}

struct OpenNode {
    node: ImportedNode,
    /// `KeyType="1"`: entries reference `Location` instead of `TrackID`.
    by_location: bool,
    root: bool,
}

pub fn parse<R: BufRead>(input: R) -> Result<ImportedLibrary> {
    let xml = read_utf8_lossy(input)?;
    let mut reader = Reader::from_reader(xml.as_bytes());
    let mut buf = Vec::new();
    let mut out = ImportedLibrary {
        app: "rekordbox",
        ..Default::default()
    };
    let mut seen_root = false;
    let mut in_collection = false;
    let mut in_playlists = false;
    let mut current: Option<(ImportedTrack, HashSet<u8>)> = None;
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut by_location: HashMap<String, usize> = HashMap::new();
    let mut stack: Vec<OpenNode> = Vec::new();

    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .map_err(|e| Error::Invalid(format!("Rekordbox XML: {e}")))?;
        let (e, is_empty) = match &ev {
            Event::Start(e) => (e.clone(), false),
            Event::Empty(e) => (e.clone(), true),
            Event::End(end) => {
                match end.name().as_ref() {
                    "COLLECTION" => in_collection = false,
                    "PLAYLISTS" => in_playlists = false,
                    "TRACK" if in_collection => {
                        if let Some((t, _)) = current.take() {
                            finish_track(t, &mut out, &mut by_id, &mut by_location);
                        }
                    }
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
        let a = attrs(&e);
        match e.name().as_ref() {
            "DJ_PLAYLISTS" => seen_root = true,
            "COLLECTION" => in_collection = !is_empty,
            "PLAYLISTS" => in_playlists = !is_empty,
            "TRACK" if in_collection => {
                let t = read_track(&a);
                if is_empty {
                    finish_track(t, &mut out, &mut by_id, &mut by_location);
                } else {
                    current = Some((t, HashSet::new()));
                }
            }
            "TEMPO" => {
                if let Some((t, _)) = current.as_mut() {
                    if let (Some(pos), Some(bpm)) = (num(&a, "Inizio"), num(&a, "Bpm")) {
                        if bpm > 0.0 {
                            t.beat_markers.push(BeatMarker {
                                position_sec: pos,
                                bpm,
                                beat_in_bar: int(&a, "Battito")
                                    .and_then(|b| u8::try_from(b).ok())
                                    .filter(|b| (1..=4).contains(b))
                                    .unwrap_or(1),
                            });
                        }
                    }
                }
            }
            "POSITION_MARK" => {
                if let Some((t, slots)) = current.as_mut() {
                    if let Some(cue) = read_mark(&a, slots) {
                        t.cues.push(cue);
                    } else {
                        out.warnings.push(Warning::new(
                            WarningKind::UnsupportedCue,
                            format!(
                                "{}: position mark type {:?} skipped",
                                t.track.path,
                                a.get("Type")
                            ),
                        ));
                    }
                }
            }
            "NODE" if in_playlists => {
                let name = text(&a, "Name");
                let root = stack.is_empty() && name == "ROOT";
                let node = match int(&a, "Type") {
                    Some(1) => ImportedNode::list(name, NodeKind::Playlist, Vec::new()),
                    _ => ImportedNode::folder(name, Vec::new()),
                };
                stack.push(OpenNode {
                    node,
                    by_location: int(&a, "KeyType") == Some(1),
                    root,
                });
                if is_empty {
                    close_node(&mut stack, &mut out.nodes);
                }
            }
            "TRACK" if in_playlists => {
                if let Some(open) = stack.last_mut() {
                    let key = text(&a, "Key");
                    let idx = if open.by_location {
                        by_location.get(&file_url_to_path(&key)).copied()
                    } else {
                        by_id.get(&key).copied()
                    };
                    match idx {
                        Some(i) => open.node.tracks.push(i),
                        None => out.warnings.push(Warning::new(
                            WarningKind::Skipped,
                            format!("playlist \"{}\": unknown track {key}", open.node.name),
                        )),
                    }
                }
            }
            _ => {}
        }
        buf.clear();
    }
    if !seen_root {
        return Err(Error::Invalid("not a rekordbox XML file".into()));
    }
    Ok(out)
}

fn read_track(a: &HashMap<String, String>) -> ImportedTrack {
    let track = Track {
        path: file_url_to_path(&text(a, "Location")),
        title: text(a, "Name"),
        artist: text(a, "Artist"),
        album: text(a, "Album"),
        genre: text(a, "Genre"),
        comment: text(a, "Comments"),
        year: int(a, "Year").filter(|y| *y > 0).map(|y| y as i32),
        track_no: a.get("TrackNumber").and_then(|n| parse_track_no(n)),
        duration_sec: num(a, "TotalTime").filter(|d| *d > 0.0),
        bitrate: int(a, "BitRate").filter(|b| *b > 0).map(|b| b as u32),
        samplerate: num(a, "SampleRate").filter(|s| *s > 0.0).map(|s| s as u32),
        file_size: int(a, "Size").filter(|s| *s > 0).map(|s| s as u64),
        bpm: num(a, "AverageBpm").filter(|b| *b > 0.0),
        key: a.get("Tonality").and_then(|k| k.parse().ok()),
        // 0, 51, 102, 153, 204, 255 -> 0..=5 stars
        rating: int(a, "Rating").map_or(0, |r| ((r.clamp(0, 255) + 25) / 51) as u8),
        color: a.get("Colour").and_then(|c| colour(c)),
        date_added: a
            .get("DateAdded")
            .and_then(|d| parse_datetime(d))
            .unwrap_or(0),
        ..Track::default()
    };
    ImportedTrack {
        external_id: text(a, "TrackID"),
        track,
        cues: Vec::new(),
        beat_markers: Vec::new(),
    }
}

fn read_mark(a: &HashMap<String, String>, slots: &mut HashSet<u8>) -> Option<Cue> {
    let start_sec = num(a, "Start")?;
    let end = num(a, "End");
    let num_ = int(a, "Num").unwrap_or(-1);
    let slot = u8::try_from(num_)
        .ok()
        .filter(|s| *s < HOT_CUE_SLOTS && !slots.contains(s));
    let length_sec = end.map_or(0.0, |e| (e - start_sec).max(0.0));
    let (kind, slot, length_sec) = match int(a, "Type").unwrap_or(mark_type::CUE) {
        mark_type::CUE => match slot {
            Some(s) => (CueKind::HotCue, Some(s), 0.0),
            None => (CueKind::Memory, None, 0.0),
        },
        mark_type::LOOP if length_sec > 0.0 => (CueKind::Loop, slot, length_sec),
        mark_type::LOOP => match slot {
            Some(s) => (CueKind::HotCue, Some(s), 0.0),
            None => (CueKind::Memory, None, 0.0),
        },
        mark_type::FADE_IN => (CueKind::FadeIn, None, length_sec),
        mark_type::FADE_OUT => (CueKind::FadeOut, None, length_sec),
        mark_type::LOAD => (CueKind::Load, None, 0.0),
        _ => return None,
    };
    if let Some(s) = slot {
        slots.insert(s);
    }
    // Not in the official spec, but written by rekordbox for hot cues.
    let color = match (int(a, "Red"), int(a, "Green"), int(a, "Blue")) {
        (Some(r), Some(g), Some(b)) => Some(
            ((r.clamp(0, 255) as u32) << 16)
                | ((g.clamp(0, 255) as u32) << 8)
                | b.clamp(0, 255) as u32,
        ),
        _ => None,
    };
    Some(Cue {
        id: 0,
        track_id: 0,
        kind,
        slot,
        start_sec,
        length_sec,
        label: text(a, "Name"),
        color,
    })
}

fn finish_track(
    mut t: ImportedTrack,
    out: &mut ImportedLibrary,
    by_id: &mut HashMap<String, usize>,
    by_location: &mut HashMap<String, usize>,
) {
    if t.track.path.is_empty() {
        out.warnings.push(Warning::new(
            WarningKind::Skipped,
            format!("track {} without Location", t.external_id),
        ));
        return;
    }
    t.cues.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    t.beat_markers
        .sort_by(|a, b| a.position_sec.total_cmp(&b.position_sec));
    t.beat_markers
        .dedup_by(|a, b| (a.position_sec - b.position_sec).abs() < 1e-6);
    // Rekordbox writes one TEMPO per bar for dynamic grids; merge runs of equal tempo.
    t.beat_markers.dedup_by(|next, prev| {
        if (next.bpm - prev.bpm).abs() >= 1e-3 {
            return false;
        }
        let beats = (next.position_sec - prev.position_sec) * prev.bpm / 60.0;
        (beats - beats.round()).abs() * 60.0 / prev.bpm < 0.002
    });
    if t.external_id.is_empty() {
        t.external_id = t.track.path.clone();
    }
    by_id.insert(t.external_id.clone(), out.tracks.len());
    by_location.insert(t.track.path.clone(), out.tracks.len());
    out.tracks.push(t);
}

fn close_node(stack: &mut Vec<OpenNode>, top: &mut Vec<ImportedNode>) {
    let Some(open) = stack.pop() else { return };
    let mut nodes = if open.root {
        open.node.children
    } else {
        vec![open.node]
    };
    match stack.last_mut() {
        Some(parent) => parent.node.children.append(&mut nodes),
        None => top.append(&mut nodes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(colour("0xFF0000"), Some(0xFF0000));
        assert_eq!(colour("#660099"), Some(0x660099));
        assert_eq!(colour("red"), None);
    }

    #[test]
    fn rejects_other_xml() {
        assert!(parse(&b"<NML VERSION=\"19\"/>"[..]).is_err());
    }

    #[test]
    fn invalid_utf8_does_not_stop_the_import() {
        let xml = b"<DJ_PLAYLISTS><COLLECTION>\
            <TRACK TrackID=\"1\" Name=\"Caf\xE9 &amp; Bar\" Location=\"file://localhost/a.mp3\"/>\
            <TRACK TrackID=\"2\" Name=\"Next\" Location=\"file://localhost/b.mp3\"/>\
            </COLLECTION></DJ_PLAYLISTS>";
        let lib = parse(&xml[..]).unwrap();
        let titles: Vec<_> = lib.tracks.iter().map(|t| t.track.title.as_str()).collect();
        assert_eq!(titles, ["Caf\u{FFFD} & Bar", "Next"]);
    }
}

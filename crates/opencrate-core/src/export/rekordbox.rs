// SPDX-License-Identifier: GPL-3.0-or-later
//! Rekordbox XML writer (`DJ_PLAYLISTS Version="1.0.0"`).
//!
//! Rekordbox reads it via Preferences → Advanced → Database → "rekordbox xml"; the playlists
//! then appear under "rekordbox xml" in the tree and can be imported from there.

use std::io::{self, Write};

use super::xml::attr;
use super::{ExportSet, ExportTrack};
use crate::beatgrid;
use crate::import::ImportedNode;
use crate::import::util::civil_from_days;
use crate::key::KeyNotation;
use crate::model::{CueKind, NodeKind};

pub const FILE_NAME: &str = "rekordbox.xml";

pub fn write(set: &ExportSet, w: &mut dyn Write) -> io::Result<()> {
    writeln!(w, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(w)?;
    writeln!(w, r#"<DJ_PLAYLISTS Version="1.0.0">"#)?;
    writeln!(
        w,
        r#"  <PRODUCT Name="OpenCrate" Version="{}" Company="OpenCrate"/>"#,
        crate::VERSION
    )?;
    writeln!(w, r#"  <COLLECTION Entries="{}">"#, set.tracks.len())?;
    for (i, t) in set.tracks.iter().enumerate() {
        write_track(w, i + 1, t)?;
    }
    writeln!(w, "  </COLLECTION>")?;
    writeln!(w, "  <PLAYLISTS>")?;
    writeln!(
        w,
        r#"    <NODE Type="0" Name="ROOT" Count="{}">"#,
        set.nodes.len()
    )?;
    write_nodes(w, &set.nodes, 3)?;
    writeln!(w, "    </NODE>")?;
    writeln!(w, "  </PLAYLISTS>")?;
    writeln!(w, "</DJ_PLAYLISTS>")
}

/// `Kind` attribute from the file extension.
fn kind(file: &str) -> String {
    let ext = file
        .rsplit_once('.')
        .map_or("", |(_, e)| e)
        .to_ascii_uppercase();
    match ext.as_str() {
        "AIF" | "AIFF" => "AIFF File".into(),
        "" => "File".into(),
        e => format!("{e} File"),
    }
}

fn write_track(w: &mut dyn Write, id: usize, et: &ExportTrack) -> io::Result<()> {
    let t = &et.track;
    write!(
        w,
        r#"    <TRACK TrackID="{id}" Name="{}" Artist="{}" Album="{}" Genre="{}" Kind="{}""#,
        attr(&t.title),
        attr(&t.artist),
        attr(&t.album),
        attr(&t.genre),
        kind(&et.target.file)
    )?;
    if let Some(s) = t.file_size {
        write!(w, r#" Size="{s}""#)?;
    }
    if let Some(d) = t.duration_sec {
        write!(w, r#" TotalTime="{}""#, d.round() as i64)?;
    }
    if let Some(n) = t.track_no {
        write!(w, r#" TrackNumber="{n}""#)?;
    }
    if let Some(y) = t.year {
        write!(w, r#" Year="{y}""#)?;
    }
    if let Some(bpm) = t.bpm {
        write!(w, r#" AverageBpm="{bpm:.2}""#)?;
    }
    if t.date_added > 0 {
        let (y, m, d) = civil_from_days(t.date_added.div_euclid(86_400));
        write!(w, r#" DateAdded="{y:04}-{m:02}-{d:02}""#)?;
    }
    if let Some(b) = t.bitrate {
        write!(w, r#" BitRate="{b}""#)?;
    }
    if let Some(sr) = t.samplerate {
        write!(w, r#" SampleRate="{sr}""#)?;
    }
    write!(
        w,
        r#" Comments="{}" Rating="{}" Location="{}""#,
        attr(&t.comment),
        u32::from(t.rating.min(5)) * 51,
        attr(&et.target.file_url())
    )?;
    if let Some(k) = t.key {
        write!(w, r#" Tonality="{}""#, k.format(KeyNotation::Classic))?;
    }
    if let Some(c) = t.color {
        write!(w, r#" Colour="0x{c:06X}""#)?;
    }
    writeln!(w, ">")?;

    for m in beatgrid::non_negative(&et.beat_markers) {
        writeln!(
            w,
            r#"      <TEMPO Inizio="{:.3}" Bpm="{:.2}" Metro="4/4" Battito="{}"/>"#,
            m.position_sec,
            m.bpm,
            m.beat_in_bar.clamp(1, 4)
        )?;
    }
    let mut cues: Vec<_> = et.cues.iter().collect();
    cues.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    for c in cues {
        let ty = match c.kind {
            CueKind::HotCue | CueKind::Memory => 0,
            CueKind::FadeIn => 1,
            CueKind::FadeOut => 2,
            CueKind::Load => 3,
            CueKind::Loop => 4,
        };
        write!(
            w,
            r#"      <POSITION_MARK Name="{}" Type="{ty}" Start="{:.3}""#,
            attr(&c.label),
            c.start_sec
        )?;
        if c.kind == CueKind::Loop {
            write!(w, r#" End="{:.3}""#, c.start_sec + c.length_sec)?;
        }
        let num = c.slot.filter(|&s| s < 8).map_or(-1, i32::from);
        write!(w, r#" Num="{num}""#)?;
        if let (Some(rgb), true) = (c.color, num >= 0) {
            write!(
                w,
                r#" Red="{}" Green="{}" Blue="{}""#,
                rgb >> 16 & 0xFF,
                rgb >> 8 & 0xFF,
                rgb & 0xFF
            )?;
        }
        writeln!(w, "/>")?;
    }
    writeln!(w, "    </TRACK>")
}

fn write_nodes(w: &mut dyn Write, nodes: &[ImportedNode], depth: usize) -> io::Result<()> {
    let pad = "  ".repeat(depth);
    for n in nodes {
        let name = if n.name.trim().is_empty() {
            "Unnamed"
        } else {
            &n.name
        };
        match n.kind {
            NodeKind::Folder => {
                writeln!(
                    w,
                    r#"{pad}<NODE Type="0" Name="{}" Count="{}">"#,
                    attr(name),
                    n.children.len()
                )?;
                write_nodes(w, &n.children, depth + 1)?;
                writeln!(w, "{pad}</NODE>")?;
            }
            NodeKind::Playlist | NodeKind::Crate => {
                writeln!(
                    w,
                    r#"{pad}<NODE Name="{}" Type="1" KeyType="0" Entries="{}">"#,
                    attr(name),
                    n.tracks.len()
                )?;
                for &t in &n.tracks {
                    writeln!(w, r#"{pad}  <TRACK Key="{}"/>"#, t + 1)?;
                }
                writeln!(w, "{pad}</NODE>")?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind("a.mp3"), "MP3 File");
        assert_eq!(kind("a.aif"), "AIFF File");
        assert_eq!(kind("a.Flac"), "FLAC File");
        assert_eq!(kind("noext"), "File");
    }
}

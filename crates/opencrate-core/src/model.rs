// SPDX-License-Identifier: GPL-3.0-or-later
//! OpenCrate's own data model.
//!
//! All times are seconds (`f64`), colours are `0xRRGGBB`, timestamps are Unix seconds.

use serde::{Deserialize, Serialize};

use crate::key::Key;

pub type TrackId = i64;
pub type NodeId = i64;
pub type CueId = i64;

/// A colour as `0xRRGGBB`.
pub type Rgb = u32;

/// Number of hot-cue pads.
pub const HOT_CUE_SLOTS: u8 = 8;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Track {
    /// `0` for a track that has not been stored yet.
    pub id: TrackId,
    /// Absolute path of the audio file on this computer.
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub comment: String,
    pub year: Option<i32>,
    pub track_no: Option<u32>,
    pub duration_sec: Option<f64>,
    /// kbit/s
    pub bitrate: Option<u32>,
    /// Hz
    pub samplerate: Option<u32>,
    pub file_size: Option<u64>,
    pub file_mtime: Option<i64>,
    pub bpm: Option<f64>,
    /// Analysis must not change BPM or beatgrid.
    pub bpm_locked: bool,
    pub key: Option<Key>,
    /// 0 (unrated) … 5 stars
    pub rating: u8,
    /// Energy level 1 (calm) … 10 (peak); estimated by the analysis, editable.
    #[serde(default)]
    pub energy: Option<u8>,
    pub color: Option<Rgb>,
    pub date_added: i64,
    pub analyzed_at: Option<i64>,
    /// The audio file was not found at `path` during the last check.
    pub missing: bool,
}

/// One field set to the same value on several tracks (multi-track editing).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackChange {
    Artist(String),
    Album(String),
    Genre(String),
    Comment(String),
    Year(Option<i32>),
    /// 0 … 5
    Rating(u8),
    /// 1 … 10, `None` = unknown.
    Energy(Option<u8>),
    Color(Option<Rgb>),
}

impl TrackChange {
    pub fn apply(&self, t: &mut Track) {
        match self {
            Self::Artist(v) => t.artist.clone_from(v),
            Self::Album(v) => t.album.clone_from(v),
            Self::Genre(v) => t.genre.clone_from(v),
            Self::Comment(v) => t.comment.clone_from(v),
            Self::Year(v) => t.year = *v,
            Self::Rating(v) => t.rating = (*v).min(5),
            Self::Energy(v) => t.energy = v.map(|e| e.clamp(1, 10)),
            Self::Color(v) => t.color = *v,
        }
    }
}

impl Track {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..Default::default()
        }
    }

    /// File name without directory, useful as fallback title.
    pub fn file_name(&self) -> &str {
        self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CueKind {
    /// A cue point on one of the 8 pads (`slot` is set).
    HotCue,
    /// A cue point without pad.
    Memory,
    /// A loop (`length_sec > 0`); may sit on a pad.
    Loop,
    /// Position the deck jumps to when the track is loaded (Mixxx main cue, Traktor load marker).
    Load,
    FadeIn,
    FadeOut,
}

impl CueKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CueKind::HotCue => "hotcue",
            CueKind::Memory => "memory",
            CueKind::Loop => "loop",
            CueKind::Load => "load",
            CueKind::FadeIn => "fade_in",
            CueKind::FadeOut => "fade_out",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "hotcue" => CueKind::HotCue,
            "memory" => CueKind::Memory,
            "loop" => CueKind::Loop,
            "load" => CueKind::Load,
            "fade_in" => CueKind::FadeIn,
            "fade_out" => CueKind::FadeOut,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub id: CueId,
    pub track_id: TrackId,
    pub kind: CueKind,
    /// Pad `0..=7`, `None` = not on a pad.
    pub slot: Option<u8>,
    pub start_sec: f64,
    /// Loop length; `0` for everything that is not a loop.
    pub length_sec: f64,
    pub label: String,
    pub color: Option<Rgb>,
}

impl Cue {
    pub fn hot_cue(slot: u8, start_sec: f64) -> Self {
        Self {
            id: 0,
            track_id: 0,
            kind: CueKind::HotCue,
            slot: Some(slot),
            start_sec,
            length_sec: 0.0,
            label: String::new(),
            color: None,
        }
    }

    pub fn memory(start_sec: f64) -> Self {
        Self {
            kind: CueKind::Memory,
            slot: None,
            ..Self::hot_cue(0, start_sec)
        }
    }

    pub fn looped(slot: Option<u8>, start_sec: f64, length_sec: f64) -> Self {
        Self {
            kind: CueKind::Loop,
            slot,
            length_sec,
            ..Self::hot_cue(0, start_sec)
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn with_color(mut self, color: Rgb) -> Self {
        self.color = Some(color);
        self
    }
}

/// A beat at `position_sec`; the tempo `bpm` applies until the next marker.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BeatMarker {
    pub position_sec: f64,
    pub bpm: f64,
    /// Position of this beat within the bar, `1..=4` (1 = downbeat).
    pub beat_in_bar: u8,
}

impl BeatMarker {
    pub fn new(position_sec: f64, bpm: f64) -> Self {
        Self {
            position_sec,
            bpm,
            beat_in_bar: 1,
        }
    }
}

/// Stored waveform data (format defined by the analysis module, identified by `version`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waveform {
    pub version: u32,
    pub overview: Vec<u8>,
    pub detail: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Folder,
    /// Ordered list, may contain a track several times.
    Playlist,
    /// Unordered set of tracks.
    Crate,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Folder => "folder",
            NodeKind::Playlist => "playlist",
            NodeKind::Crate => "crate",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "folder" => NodeKind::Folder,
            "playlist" => NodeKind::Playlist,
            "crate" => NodeKind::Crate,
            _ => return None,
        })
    }

    pub fn holds_tracks(self) -> bool {
        !matches!(self, NodeKind::Folder)
    }
}

/// Folder, playlist or crate in the library tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    /// `None` = top level.
    pub parent_id: Option<NodeId>,
    pub name: String,
    pub kind: NodeKind,
    pub position: i64,
    /// A smart playlist: its tracks follow rules (`smart.rs`) and are not edited by hand.
    #[serde(default)]
    pub smart: bool,
}

/// Origin of a track in another application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackSource {
    pub app: String,
    pub external_id: String,
    pub imported_at: i64,
}

/// Counts shown in the UI and the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LibraryStats {
    pub tracks: u64,
    pub missing: u64,
    pub analyzed: u64,
    pub hot_cues: u64,
    pub cues: u64,
    pub playlists: u64,
    pub crates: u64,
    pub folders: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_handles_both_separators() {
        assert_eq!(Track::new("/music/a/b.mp3").file_name(), "b.mp3");
        assert_eq!(Track::new(r"E:\Music\c.flac").file_name(), "c.flac");
        assert_eq!(Track::new("plain.wav").file_name(), "plain.wav");
    }

    #[test]
    fn kinds_roundtrip() {
        for k in [
            CueKind::HotCue,
            CueKind::Memory,
            CueKind::Loop,
            CueKind::Load,
            CueKind::FadeIn,
            CueKind::FadeOut,
        ] {
            assert_eq!(CueKind::parse(k.as_str()), Some(k));
        }
        for k in [NodeKind::Folder, NodeKind::Playlist, NodeKind::Crate] {
            assert_eq!(NodeKind::parse(k.as_str()), Some(k));
        }
    }
}

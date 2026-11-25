// SPDX-License-Identifier: GPL-3.0-or-later
//! Writer for Rekordbox analysis files (`PIONEER/USBANLZ/…/ANLZ0000.DAT` and `.EXT`).
//!
//! Layout from the reverse-engineering work of Deep Symmetry (djl-analysis.deepsymmetry.org,
//! crate-digger `rekordbox_anlz.ksy`), cross-checked with python-prodj-link (`usbanlz.py`) and
//! real rekordbox exports. Everything is big-endian. Each file: `PMAI` header, then tagged
//! sections `[fourcc][len_header u32][len_tag u32][header fields][body]`.
//!
//! - `.DAT`: PPTH path, PVBR seek index, PQTZ beat grid, PWAV / PWV2 monochrome previews,
//!   PCOB hot cues and memory cues.
//! - `.EXT`: PPTH, PWV3 monochrome detail, PCOB ×2, PCO2 ×2 (cues with names and colours),
//!   PWV5 colour detail.

use crate::beatgrid;
use crate::model::{BeatMarker, Cue, CueKind, Waveform};

/// Points per second of PWV3/PWV5 (header constant 0x96 = 150), same as OpenCrate's detail.
const DETAIL_RATE: f64 = 150.0;
const PREVIEW_COLUMNS: usize = 400;
const TINY_COLUMNS: usize = 100;

/// What the analysis files describe for one track.
pub struct AnlzInput<'a> {
    /// Device path, e.g. `/Contents/Artist/track.mp3`.
    pub device_path: &'a str,
    pub duration_sec: f64,
    pub file_size: u64,
    pub is_mp3: bool,
    pub markers: &'a [BeatMarker],
    pub cues: &'a [Cue],
    pub waveform: Option<&'a Waveform>,
}

fn u16b(v: u16, out: &mut Vec<u8>) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn u32b(v: u32, out: &mut Vec<u8>) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// A tagged section: `fourcc`, header length (12 + `header`), total length, header, body.
fn section(fourcc: &[u8; 4], header: &[u8], body: &[u8]) -> Vec<u8> {
    let len_header = 12 + header.len();
    let mut out = Vec::with_capacity(len_header + body.len());
    out.extend_from_slice(fourcc);
    u32b(len_header as u32, &mut out);
    u32b((len_header + body.len()) as u32, &mut out);
    out.extend_from_slice(header);
    out.extend_from_slice(body);
    out
}

fn file(sections: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = 28 + sections.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"PMAI");
    u32b(28, &mut out);
    u32b(total as u32, &mut out);
    // Constant tail of the file header, as written by rekordbox.
    out.extend_from_slice(&[0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for s in sections {
        out.extend_from_slice(s);
    }
    out
}

fn utf16be_nul(s: &str) -> Vec<u8> {
    let mut out: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
    out.extend_from_slice(&[0, 0]);
    out
}

fn path_section(path: &str) -> Vec<u8> {
    let body = utf16be_nul(path);
    section(b"PPTH", &(body.len() as u32).to_be_bytes(), &body)
}

/// Seek index: 400 byte offsets for VBR files. Rekordbox writes zeros for constant bitrate
/// files, with the file size as the last entry for MP3s; OpenCrate does the same.
fn vbr_section(input: &AnlzInput<'_>) -> Vec<u8> {
    let mut body = Vec::with_capacity(401 * 4);
    for i in 0..401 {
        let v = if i == 400 && input.is_mp3 {
            input.file_size.min(u64::from(u32::MAX)) as u32
        } else {
            0
        };
        u32b(v, &mut body);
    }
    section(b"PVBR", &0u32.to_be_bytes(), &body)
}

/// Every beat until the end of the track: `(beat in bar 1–4, centi-BPM, ms)`.
pub(crate) fn beats(markers: &[BeatMarker], duration: f64) -> Vec<(u16, u16, u32)> {
    let markers = beatgrid::non_negative(markers);
    let mut out = Vec::new();
    for (i, m) in markers.iter().enumerate() {
        if m.bpm <= 0.0 {
            continue;
        }
        let step = 60.0 / m.bpm;
        let end = markers.get(i + 1).map_or(duration, |n| n.position_sec);
        let tempo = (m.bpm * 100.0).round().clamp(0.0, f64::from(u16::MAX)) as u16;
        let mut k: u64 = 0;
        loop {
            let t = m.position_sec + step * k as f64;
            if t >= end - 1e-9 || t > duration {
                break;
            }
            let bar = ((u64::from(m.beat_in_bar.max(1)) - 1 + k) % 4) as u16 + 1;
            out.push((bar, tempo, (t * 1000.0).round() as u32));
            k += 1;
        }
    }
    out
}

fn beat_grid_section(input: &AnlzInput<'_>) -> Vec<u8> {
    let beats = beats(input.markers, input.duration_sec);
    let mut header = Vec::new();
    u32b(0, &mut header);
    u32b(0x0008_0000, &mut header);
    u32b(beats.len() as u32, &mut header);
    let mut body = Vec::with_capacity(beats.len() * 8);
    for (bar, tempo, ms) in beats {
        u16b(bar, &mut body);
        u16b(tempo, &mut body);
        u32b(ms, &mut body);
    }
    section(b"PQTZ", &header, &body)
}

// ---- Waveforms ----------------------------------------------------------------------------

/// `[peak, low, mid, high]` of point `i` (0 when out of range).
fn point(data: &[u8], i: usize) -> [u8; 4] {
    data.get(i * 4..i * 4 + 4)
        .map_or([0; 4], |p| [p[0], p[1], p[2], p[3]])
}

/// Maximum over the points `a..b`.
fn max_point(data: &[u8], a: usize, b: usize) -> [u8; 4] {
    let mut m = [0u8; 4];
    for i in a..b.max(a + 1) {
        let p = point(data, i);
        for k in 0..4 {
            m[k] = m[k].max(p[k]);
        }
    }
    m
}

/// Monochrome column byte: height (0–31) in the low 5 bits, "whiteness" (0–7) in the top 3.
/// Whiteness follows the share of treble, so hi-hats look brighter than kicks.
fn mono_byte(p: [u8; 4]) -> u8 {
    let height = (u32::from(p[0]) * 31 / 255) as u8;
    let sum = u32::from(p[1]) + u32::from(p[2]) + u32::from(p[3]);
    let white = if sum == 0 {
        0
    } else {
        ((u32::from(p[3]) * 2 + u32::from(p[2])) * 7 / (2 * sum)).min(7) as u8
    };
    white << 5 | height
}

/// Resamples `n` source points into `cols` columns (maximum per column).
fn columns(data: &[u8], cols: usize) -> Vec<[u8; 4]> {
    let n = data.len() / 4;
    (0..cols)
        .map(|c| {
            if n == 0 {
                return [0; 4];
            }
            let a = c * n / cols;
            let b = ((c + 1) * n / cols).min(n);
            max_point(data, a, b)
        })
        .collect()
}

fn preview_sections(w: Option<&Waveform>) -> [Vec<u8>; 2] {
    let src = w.map_or(&[][..], |w| w.overview.as_slice());
    let preview: Vec<u8> = columns(src, PREVIEW_COLUMNS)
        .into_iter()
        .map(mono_byte)
        .collect();
    let tiny: Vec<u8> = columns(src, TINY_COLUMNS)
        .into_iter()
        .map(|p| (u32::from(p[0]) * 15 / 255) as u8)
        .collect();
    let header = |n: usize| {
        let mut h = Vec::new();
        u32b(n as u32, &mut h);
        u32b(0x0001_0000, &mut h);
        h
    };
    [
        section(b"PWAV", &header(preview.len()), &preview),
        section(b"PWV2", &header(tiny.len()), &tiny),
    ]
}

/// Detail points at 150/s for the whole track (OpenCrate's detail has the same rate).
fn detail_points(w: Option<&Waveform>, duration: f64) -> Vec<[u8; 4]> {
    let n = (duration * DETAIL_RATE).ceil().max(0.0) as usize;
    let src = w.map_or(&[][..], |w| w.detail.as_slice());
    (0..n).map(|i| point(src, i)).collect()
}

fn detail_sections(w: Option<&Waveform>, duration: f64) -> [Vec<u8>; 2] {
    let pts = detail_points(w, duration);
    // PWV3: monochrome, 1 byte per point.
    let mono: Vec<u8> = pts.iter().map(|p| mono_byte(*p)).collect();
    let mut h3 = Vec::new();
    u32b(1, &mut h3);
    u32b(mono.len() as u32, &mut h3);
    u32b(0x0096_0000, &mut h3);
    // PWV5: colour, 2 bytes per point: red 3 bits (bass), green 3 (mids), blue 3 (treble),
    // height 5, 2 unused – from the most significant bit down.
    let mut color = Vec::with_capacity(pts.len() * 2);
    let to7 = |v: u8| u16::from(v) * 7 / 255;
    for p in &pts {
        let h = u16::from(p[0]) * 31 / 255;
        let v = to7(p[1]) << 13 | to7(p[2]) << 10 | to7(p[3]) << 7 | h << 2;
        u16b(v, &mut color);
    }
    let mut h5 = Vec::new();
    u32b(2, &mut h5);
    u32b(pts.len() as u32, &mut h5);
    u32b(0x0096_0305, &mut h5);
    [section(b"PWV3", &h3, &mono), section(b"PWV5", &h5, &color)]
}

// ---- Cues -----------------------------------------------------------------------------------

/// The 62 rekordbox hot cue colours (index 1–62), from the reverse-engineering notes.
const HOT_CUE_PALETTE: [u32; 62] = [
    0x305aff, 0x5073ff, 0x508cff, 0x50a0ff, 0x50b4ff, 0x50b0f2, 0x50aee8, 0x45acdb, 0x00e0ff,
    0x19daf0, 0x32d2e6, 0x21b4b9, 0x20aaa0, 0x1fa392, 0x19a08c, 0x14a584, 0x14aa7d, 0x10b176,
    0x30d26e, 0x37de5a, 0x3ceb50, 0x28e214, 0x7dc13d, 0x8cc832, 0x9bd723, 0xa5e116, 0xa5dc0a,
    0xaad208, 0xb4c805, 0xb4be04, 0xbab404, 0xc3af04, 0xe1aa00, 0xffa000, 0xff9600, 0xff8c00,
    0xff7500, 0xe0641b, 0xe0461e, 0xe0301e, 0xe02823, 0xe62828, 0xff376f, 0xff2d6f, 0xff127b,
    0xf51e8c, 0xeb2da0, 0xe637b4, 0xde44cf, 0xde448d, 0xe630b4, 0xe619dc, 0xe600ff, 0xdc00ff,
    0xcc00ff, 0xb432ff, 0xb93cff, 0xc542ff, 0xaa5aff, 0xaa72ff, 0x8272ff, 0x6473ff,
];

/// The 8 rekordbox colour labels (index 1–8: pink, red, orange, yellow, green, aqua, blue,
/// purple), used for memory cues and track colours.
pub(crate) const LABEL_COLORS: [u32; 8] = [
    0xf870f8, 0xe03c3c, 0xff8c1a, 0xf2d21b, 0x32be44, 0x1fb5c9, 0x3c78e0, 0x9a4ce0,
];

fn dist(a: u32, b: u32) -> u32 {
    let d = |s: u32| {
        let x = ((a >> s) & 0xff) as i32 - ((b >> s) & 0xff) as i32;
        (x * x) as u32
    };
    d(16) + d(8) + d(0)
}

/// 1-based index of the nearest colour in `palette`.
pub(crate) fn nearest(palette: &[u32], rgb: u32) -> u8 {
    palette
        .iter()
        .enumerate()
        .min_by_key(|(_, c)| dist(**c, rgb))
        .map_or(0, |(i, _)| i as u8 + 1)
}

struct CueOut {
    hot_cue: u32,
    is_loop: bool,
    ms: u32,
    loop_ms: u32,
    label: String,
    color: Option<u32>,
}

/// Hot cues (pads 0–7, plus loops on pads) and memory cues (memory cues, loops without pad and
/// the load cue – rekordbox's players start at the first memory cue).
fn split_cues(cues: &[Cue]) -> (Vec<CueOut>, Vec<CueOut>) {
    let mut hot = Vec::new();
    let mut memory = Vec::new();
    let ms = |s: f64| (s.max(0.0) * 1000.0).round() as u32;
    for c in cues {
        let is_loop = c.kind == CueKind::Loop && c.length_sec > 0.0;
        let out = CueOut {
            hot_cue: 0,
            is_loop,
            ms: ms(c.start_sec),
            loop_ms: if is_loop {
                ms(c.start_sec + c.length_sec)
            } else {
                u32::MAX
            },
            label: c.label.clone(),
            color: c.color,
        };
        match (c.kind, c.slot) {
            (CueKind::HotCue | CueKind::Loop, Some(slot)) if slot < 8 => hot.push(CueOut {
                hot_cue: u32::from(slot) + 1,
                ..out
            }),
            (CueKind::HotCue | CueKind::Memory | CueKind::Loop | CueKind::Load, _) => {
                memory.push(out)
            }
            // Fade markers have no rekordbox equivalent on the players.
            (CueKind::FadeIn | CueKind::FadeOut, _) => {}
        }
    }
    hot.sort_by_key(|c| c.hot_cue);
    memory.sort_by_key(|c| c.ms);
    memory.dedup_by_key(|c| (c.ms, c.loop_ms));
    (hot, memory)
}

/// PCOB with PCPT entries.
fn cue_list(list_type: u32, cues: &[CueOut]) -> Vec<u8> {
    let mut header = Vec::new();
    u32b(list_type, &mut header);
    u16b(0, &mut header);
    u16b(cues.len() as u16, &mut header);
    u32b(0xFFFF_FFFF, &mut header);
    let n = cues.len();
    let mut body = Vec::new();
    for (i, c) in cues.iter().enumerate() {
        let mut e = Vec::with_capacity(56);
        e.extend_from_slice(b"PCPT");
        u32b(28, &mut e);
        u32b(56, &mut e);
        u32b(c.hot_cue, &mut e);
        u32b(0, &mut e); // status: not an active loop
        u32b(0x0001_0000, &mut e);
        // Linked list in time order: previous / next index (0xFFFF = none).
        u16b(if i == 0 { 0xFFFF } else { (i - 1) as u16 }, &mut e);
        u16b(if i + 1 == n { 0xFFFF } else { (i + 1) as u16 }, &mut e);
        e.push(if c.is_loop { 2 } else { 1 });
        e.push(0);
        u16b(1000, &mut e);
        u32b(c.ms, &mut e);
        u32b(c.loop_ms, &mut e);
        e.extend_from_slice(&[0; 16]);
        body.extend_from_slice(&e);
    }
    section(b"PCOB", &header, &body)
}

/// PCO2 with PCP2 entries (names and colours, nxs2 and newer).
fn extended_cue_list(list_type: u32, cues: &[CueOut]) -> Vec<u8> {
    let mut header = Vec::new();
    u32b(list_type, &mut header);
    u16b(cues.len() as u16, &mut header);
    u16b(0, &mut header);
    let mut body = Vec::new();
    for c in cues {
        // An empty name is stored with length 0 and no bytes (not as a lone NUL).
        let comment = if c.label.is_empty() {
            Vec::new()
        } else {
            utf16be_nul(&c.label)
        };
        let len_entry = 68 + comment.len();
        let mut e = Vec::with_capacity(len_entry);
        e.extend_from_slice(b"PCP2");
        u32b(16, &mut e);
        u32b(len_entry as u32, &mut e);
        u32b(c.hot_cue, &mut e);
        e.push(if c.is_loop { 2 } else { 1 });
        e.push(0);
        u16b(1000, &mut e);
        u32b(c.ms, &mut e);
        u32b(c.loop_ms, &mut e);
        // Memory cues: colour label 1–8 (0 = none).
        let memory_color = match (c.hot_cue, c.color) {
            (0, Some(rgb)) => nearest(&LABEL_COLORS, rgb),
            _ => 0,
        };
        e.push(memory_color);
        e.extend_from_slice(&[0; 7]);
        u16b(0, &mut e); // loop numerator (not quantised)
        u16b(0, &mut e); // loop denominator
        u32b(comment.len() as u32, &mut e);
        e.extend_from_slice(&comment);
        // Hot cues: palette index and RGB.
        match (c.hot_cue, c.color) {
            (1.., Some(rgb)) => {
                e.push(nearest(&HOT_CUE_PALETTE, rgb));
                e.extend_from_slice(&[(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
            }
            _ => e.extend_from_slice(&[0; 4]),
        }
        e.extend_from_slice(&[0; 20]);
        debug_assert_eq!(e.len(), len_entry);
        body.extend_from_slice(&e);
    }
    section(b"PCO2", &header, &body)
}

/// `ANLZ0000.DAT`
pub fn dat(input: &AnlzInput<'_>) -> Vec<u8> {
    let (hot, memory) = split_cues(input.cues);
    let [wav, wv2] = preview_sections(input.waveform);
    file(&[
        path_section(input.device_path),
        vbr_section(input),
        beat_grid_section(input),
        wav,
        wv2,
        cue_list(1, &hot),
        cue_list(0, &memory),
    ])
}

/// `ANLZ0000.EXT`
pub fn ext(input: &AnlzInput<'_>) -> Vec<u8> {
    let (hot, memory) = split_cues(input.cues);
    let [wv3, wv5] = detail_sections(input.waveform, input.duration_sec);
    file(&[
        path_section(input.device_path),
        wv3,
        cue_list(1, &hot),
        cue_list(0, &memory),
        extended_cue_list(1, &hot),
        extended_cue_list(0, &memory),
        wv5,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_cover_the_track_with_bar_positions() {
        let b = beats(&[BeatMarker::new(0.5, 120.0)], 3.0);
        assert_eq!(
            b,
            vec![
                (1, 12000, 500),
                (2, 12000, 1000),
                (3, 12000, 1500),
                (4, 12000, 2000),
                (1, 12000, 2500),
            ],
            "a beat exactly at the end of the track is left out"
        );
    }

    #[test]
    fn colours_map_to_the_nearest_palette_entry() {
        assert_eq!(nearest(&LABEL_COLORS, 0xff0000), 2, "red");
        // #32be44 is closest to palette entry 20 (#37de5a).
        assert_eq!(nearest(&HOT_CUE_PALETTE, 0x32be44), 20, "green");
    }

    #[test]
    fn mono_bytes() {
        assert_eq!(
            mono_byte([255, 255, 0, 0]),
            31,
            "loud bass: full height, no white"
        );
        assert_eq!(mono_byte([255, 0, 0, 255]) >> 5, 7, "treble: white");
        assert_eq!(mono_byte([0, 0, 0, 0]), 0);
    }
}

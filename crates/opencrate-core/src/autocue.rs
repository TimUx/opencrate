// SPDX-License-Identifier: GPL-3.0-or-later
//! Hot cues at the track's structure: intro, drop, breakdown, outro.
//!
//! Works on stored analysis data only (beat grid and three-band waveform), so it is instant. The
//! track is cut into blocks of four bars; a block is "full" when its bass level reaches 55 % of
//! the loudest block. Runs shorter than eight bars are merged into their neighbours. Cues go to
//! the bar where the bass comes in (drop), leaves for a while (breakdown) or leaves for good
//! (outro); the intro cue sits on the first downbeat. Existing hot cues are kept unless asked.

use serde::Serialize;

use crate::Result;
use crate::analysis::waveform::DETAIL_POINTS_PER_SEC;
use crate::db::Library;
use crate::model::{BeatMarker, Cue, CueKind, Rgb, TrackId, Waveform};

const BARS_PER_BLOCK: usize = 4;
/// Runs shorter than this many blocks (8 bars) are noise.
const MIN_RUN: usize = 2;
const FULL: f64 = 0.55;

pub const INTRO: Rgb = 0x32be44;
pub const DROP: Rgb = 0xe03c3c;
pub const BREAKDOWN: Rgb = 0x3c78e0;
pub const OUTRO: Rgb = 0xf2d21b;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AutoCue {
    pub label: String,
    pub start_sec: f64,
    pub color: Rgb,
}

/// Downbeat times from the grid (beat 1 of every bar), up to `until_sec`.
fn downbeats(markers: &[BeatMarker], until_sec: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for (i, m) in markers.iter().enumerate() {
        if m.bpm <= 0.0 {
            continue;
        }
        let end = markers.get(i + 1).map_or(until_sec, |n| n.position_sec);
        let step = 60.0 / m.bpm;
        let first = usize::from(m.beat_in_bar.clamp(1, 4)) - 1;
        let mut n = 0usize;
        loop {
            let t = m.position_sec + step * n as f64;
            if t >= end - 1e-9 {
                break;
            }
            if (first + n) % 4 == 0 && t >= 0.0 {
                out.push(t);
            }
            n += 1;
        }
    }
    out
}

/// Mean bass level (0…1) of the waveform between two times.
fn bass(detail: &[u8], from: f64, to: f64) -> f64 {
    let rate = f64::from(DETAIL_POINTS_PER_SEC);
    let points = detail.len() / 4;
    let a = ((from * rate) as usize).min(points);
    let b = ((to * rate) as usize).min(points);
    if b <= a {
        return 0.0;
    }
    let sum: u64 = (a..b).map(|i| u64::from(detail[4 * i + 1])).sum();
    sum as f64 / (b - a) as f64 / 255.0
}

/// Finds the structure cues of one track. Empty without beat grid or waveform.
pub fn detect(markers: &[BeatMarker], duration_sec: f64, waveform: &Waveform) -> Vec<AutoCue> {
    let bars = downbeats(markers, duration_sec);
    if bars.len() < 2 * BARS_PER_BLOCK || waveform.detail.len() < 4 {
        return Vec::new();
    }
    let blocks: Vec<(f64, f64)> = bars
        .chunks(BARS_PER_BLOCK)
        .enumerate()
        .map(|(i, c)| {
            let end = bars
                .get((i + 1) * BARS_PER_BLOCK)
                .copied()
                .unwrap_or(duration_sec);
            (c[0], bass(&waveform.detail, c[0], end))
        })
        .collect();
    let max = blocks.iter().map(|b| b.1).fold(0.0, f64::max);
    if max <= 0.0 {
        return Vec::new();
    }
    let mut full: Vec<bool> = blocks.iter().map(|b| b.1 >= FULL * max).collect();

    // Merge short runs into the previous run (the first run into the next one).
    let mut i = 0;
    while i < full.len() {
        let mut j = i;
        while j < full.len() && full[j] == full[i] {
            j += 1;
        }
        if j - i < MIN_RUN && full.len() > MIN_RUN {
            let value = if i == 0 {
                full.get(j).copied().unwrap_or(full[i])
            } else {
                full[i - 1]
            };
            for f in &mut full[i..j] {
                *f = value;
            }
            if i > 0 {
                // Re-check the merged run from its start.
                while i > 0 && full[i - 1] == value {
                    i -= 1;
                }
                continue;
            }
        }
        i = j;
    }

    let mut cues = vec![AutoCue {
        label: "Intro".into(),
        start_sec: blocks[0].0,
        color: INTRO,
    }];
    let last_full = full.iter().rposition(|&f| f);
    let mut drops = 0;
    for k in 1..full.len() {
        let t = blocks[k].0;
        if full[k] && !full[k - 1] {
            drops += 1;
            cues.push(AutoCue {
                label: if drops == 1 {
                    "Drop".into()
                } else {
                    format!("Drop {drops}")
                },
                start_sec: t,
                color: DROP,
            });
        } else if !full[k] && full[k - 1] {
            let outro = last_full.is_some_and(|l| k > l);
            cues.push(AutoCue {
                label: if outro { "Outro" } else { "Breakdown" }.into(),
                start_sec: t,
                color: if outro { OUTRO } else { BREAKDOWN },
            });
        }
    }
    // A track that stays full to the end still gets a mix-out point 16 bars before its last bar.
    if !cues.iter().any(|c| c.label == "Outro") && bars.len() > 24 {
        let t = bars[bars.len() - 16];
        if cues.last().is_none_or(|c| t > c.start_sec + 1.0) {
            cues.push(AutoCue {
                label: "Outro".into(),
                start_sec: t,
                color: OUTRO,
            });
        }
    }
    cues.truncate(8);
    cues
}

/// The track's new cue list: `found` on free pads (all pads when `replace`), in time order.
/// Cues within half a second of an existing hot cue are skipped.
pub fn place(existing: &[Cue], found: &[AutoCue], replace: bool) -> Vec<Cue> {
    let mut cues: Vec<Cue> = existing
        .iter()
        .filter(|c| !(replace && c.kind == CueKind::HotCue))
        .cloned()
        .collect();
    let mut free: Vec<u8> = (0..8)
        .filter(|s| !cues.iter().any(|c| c.slot == Some(*s)))
        .collect();
    free.reverse();
    for f in found {
        let near = cues
            .iter()
            .any(|c| c.kind == CueKind::HotCue && (c.start_sec - f.start_sec).abs() < 0.5);
        if near {
            continue;
        }
        let Some(slot) = free.pop() else { break };
        cues.push(Cue {
            label: f.label.clone(),
            ..Cue::hot_cue(slot, f.start_sec).with_color(f.color)
        });
    }
    cues
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AutoCueReport {
    pub tracks: usize,
    pub cues_set: usize,
    /// Tracks without beat grid or waveform (not analysed yet).
    pub not_analyzed: usize,
}

/// Sets structure cues on `ids` (atomically).
pub fn apply(lib: &Library, ids: &[TrackId], replace: bool) -> Result<AutoCueReport> {
    lib.transaction(|lib| {
        let mut report = AutoCueReport::default();
        for &id in ids {
            let Some(track) = lib.track(id)? else {
                continue;
            };
            let markers = lib.beat_markers(id)?;
            let wave = lib.waveform(id)?;
            let (Some(duration), Some(wave)) = (track.duration_sec, wave) else {
                report.not_analyzed += 1;
                continue;
            };
            if markers.is_empty() {
                report.not_analyzed += 1;
                continue;
            }
            let found = detect(&markers, duration, &wave);
            let existing = lib.cues(id)?;
            let cues = place(&existing, &found, replace);
            let before = existing
                .iter()
                .filter(|c| c.kind == CueKind::HotCue)
                .count();
            let after = cues.iter().filter(|c| c.kind == CueKind::HotCue).count();
            if cues != existing {
                lib.set_cues(id, &cues)?;
            }
            report.tracks += 1;
            report.cues_set += after.saturating_sub(if replace { 0 } else { before });
        }
        Ok(report)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 128 BPM, sections given as (bars, bass level 0…255).
    fn track(sections: &[(usize, u8)]) -> (Vec<BeatMarker>, f64, Waveform) {
        let bar = 4.0 * 60.0 / 128.0;
        let bars: usize = sections.iter().map(|s| s.0).sum();
        let duration = bars as f64 * bar;
        let rate = f64::from(DETAIL_POINTS_PER_SEC);
        let mut detail = Vec::new();
        let mut t0 = 0.0;
        for &(n, level) in sections {
            let points = ((t0 + n as f64 * bar) * rate) as usize - (t0 * rate) as usize;
            for _ in 0..points {
                detail.extend_from_slice(&[200, level, 120, 90]);
            }
            t0 += n as f64 * bar;
        }
        let wave = Waveform {
            version: 1,
            overview: Vec::new(),
            detail,
        };
        (vec![BeatMarker::new(0.0, 128.0)], duration, wave)
    }

    fn labels(cues: &[AutoCue]) -> Vec<(String, usize)> {
        let bar = 4.0 * 60.0 / 128.0;
        cues.iter()
            .map(|c| (c.label.clone(), (c.start_sec / bar).round() as usize))
            .collect()
    }

    #[test]
    fn typical_club_track() {
        let (m, d, w) = track(&[(16, 60), (32, 230), (16, 20), (4, 230), (28, 230), (16, 40)]);
        let s = |x: &str, b| (x.to_string(), b);
        assert_eq!(
            labels(&detect(&m, d, &w)),
            [
                s("Intro", 0),
                s("Drop", 16),
                s("Breakdown", 48),
                s("Drop 2", 64),
                s("Outro", 96)
            ]
        );
    }

    #[test]
    fn short_dip_is_ignored_and_full_ending_gets_mix_out() {
        // A 4-bar dip inside the main part is no breakdown; no quiet outro → cue 16 bars before
        // the end.
        let (m, d, w) = track(&[(8, 50), (24, 220), (4, 30), (28, 220)]);
        let s = |x: &str, b| (x.to_string(), b);
        assert_eq!(
            labels(&detect(&m, d, &w)),
            [s("Intro", 0), s("Drop", 8), s("Outro", 48)]
        );
    }

    #[test]
    fn downbeats_follow_the_bar_position() {
        // First marker on beat 3: downbeats two beats later.
        let m = [BeatMarker {
            position_sec: 0.0,
            bpm: 120.0,
            beat_in_bar: 3,
        }];
        assert_eq!(downbeats(&m, 5.0), [1.0, 3.0]);
    }

    #[test]
    fn placing_keeps_existing_pads() {
        let auto = [
            AutoCue {
                label: "Intro".into(),
                start_sec: 0.0,
                color: INTRO,
            },
            AutoCue {
                label: "Drop".into(),
                start_sec: 30.0,
                color: DROP,
            },
            AutoCue {
                label: "Outro".into(),
                start_sec: 200.0,
                color: OUTRO,
            },
        ];
        let mine = vec![
            Cue::hot_cue(0, 30.2), // near the drop: the drop is skipped
            Cue::hot_cue(1, 90.0),
        ];
        let placed = place(&mine, &auto, false);
        let pads: Vec<(Option<u8>, f64, &str)> = placed
            .iter()
            .map(|c| (c.slot, c.start_sec, c.label.as_str()))
            .collect();
        assert_eq!(
            pads,
            [
                (Some(0), 30.2, ""),
                (Some(1), 90.0, ""),
                (Some(2), 0.0, "Intro"),
                (Some(3), 200.0, "Outro")
            ]
        );
        // replace: own pads go, all found cues are placed from pad 1 on.
        let placed = place(&mine, &auto, true);
        assert_eq!(placed.len(), 3);
        assert_eq!(placed[1].slot, Some(1));
        assert_eq!(placed[1].label, "Drop");
    }
}

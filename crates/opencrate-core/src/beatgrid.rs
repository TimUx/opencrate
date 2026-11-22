// SPDX-License-Identifier: GPL-3.0-or-later
//! Beatgrid helpers: converting between lists of beat times and tempo markers.

use crate::model::BeatMarker;

/// Maximum deviation (seconds) of a beat from its constant-tempo prediction before a new
/// tempo marker is started.
const TOLERANCE_SEC: f64 = 0.002;

/// Compresses a list of beat times (seconds, ascending) into tempo markers.
///
/// Consecutive beats are merged into one marker as long as every beat lies within 2 ms of the
/// position predicted by that marker's tempo. `beat_in_bar` counts from the first beat (1..=4),
/// because none of the source formats that store beat lists carry downbeat information.
pub fn markers_from_beats(times: &[f64]) -> Vec<BeatMarker> {
    let mut markers = Vec::new();
    if times.len() < 2 {
        return markers;
    }
    let mut start = 0;
    while start < times.len() - 1 {
        let mut end = start + 1;
        while end + 1 < times.len() {
            let interval = (times[end] - times[start]) / (end - start) as f64;
            let predicted = times[start] + interval * (end + 1 - start) as f64;
            if (times[end + 1] - predicted).abs() > TOLERANCE_SEC {
                break;
            }
            end += 1;
        }
        let interval = (times[end] - times[start]) / (end - start) as f64;
        if interval > 0.0 {
            markers.push(BeatMarker {
                position_sec: times[start],
                bpm: 60.0 / interval,
                beat_in_bar: (start % 4) as u8 + 1,
            });
        }
        start = end;
    }
    markers
}

/// Expands markers into beat times up to `until_sec` (inclusive).
pub fn beat_times(markers: &[BeatMarker], until_sec: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for (i, m) in markers.iter().enumerate() {
        let end = markers.get(i + 1).map_or(until_sec, |n| n.position_sec);
        let step = 60.0 / m.bpm;
        let mut n = 0u64;
        loop {
            let t = m.position_sec + step * n as f64;
            let last = i + 1 == markers.len();
            if (last && t > until_sec + 1e-9) || (!last && t >= end - 1e-9) {
                break;
            }
            out.push(t);
            n += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_tempo_becomes_one_marker() {
        let times: Vec<f64> = (0..200).map(|i| 0.25 + i as f64 * 0.5).collect();
        let m = markers_from_beats(&times);
        assert_eq!(m.len(), 1);
        assert!((m[0].bpm - 120.0).abs() < 1e-9);
        assert_eq!(m[0].position_sec, 0.25);
    }

    #[test]
    fn tempo_change_starts_new_marker() {
        let mut times: Vec<f64> = (0..32).map(|i| i as f64 * 0.5).collect(); // 120 BPM
        let t0 = *times.last().unwrap();
        times.extend((1..33).map(|i| t0 + i as f64 * 0.46875)); // 128 BPM
        let m = markers_from_beats(&times);
        assert_eq!(m.len(), 2);
        assert!((m[0].bpm - 120.0).abs() < 1e-9);
        assert!((m[1].bpm - 128.0).abs() < 1e-9);
        assert_eq!(m[1].position_sec, t0);
        assert_eq!(m[1].beat_in_bar, 4); // beat index 31 -> 31 % 4 + 1

        // Round trip: expanding the markers gives the original beats back.
        let back = beat_times(&m, *times.last().unwrap());
        assert_eq!(back.len(), times.len());
        for (a, b) in back.iter().zip(&times) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn frame_rounding_is_ignored() {
        // Mixxx stores beats as whole frames: 128 BPM at 44.1 kHz = 20671.875 frames per beat.
        let times: Vec<f64> = (0..512)
            .map(|i| (i as f64 * 20671.875).floor() / 44100.0)
            .collect();
        assert_eq!(markers_from_beats(&times).len(), 1);
        assert!(markers_from_beats(&[1.0]).is_empty());
    }
}

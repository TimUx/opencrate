// SPDX-License-Identifier: GPL-3.0-or-later
//! Energy level 1 (calm) … 10 (peak time), estimated from stored analysis data: the three-band
//! waveform and the BPM. No decoding, so it is instant.
//!
//! A heuristic, not a trained model. Per second of audio the level of the three bands is taken;
//! the score combines
//! - loudness of the main parts (75th percentile of the per-second level, 35 %),
//! - how much of the track has full bass (seconds with bass ≥ 55 % of the loudest, 25 %),
//! - brightness (share of the high band, 15 %),
//! - tempo (90 → 0, 150 BPM → 1, 25 %).
//!
//! Values set by hand are only replaced when asked to.

use serde::Serialize;

use crate::Result;
use crate::analysis::waveform::DETAIL_POINTS_PER_SEC;
use crate::db::Library;
use crate::model::{TrackId, Waveform};

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// Energy 1–10 from the detail waveform (`[peak, low, mid, high]` per point) and the BPM.
/// `None` for tracks shorter than ten seconds or without waveform.
pub fn estimate(waveform: &Waveform, bpm: Option<f64>) -> Option<u8> {
    let rate = DETAIL_POINTS_PER_SEC as usize;
    let d = &waveform.detail;
    let points = d.len() / 4;
    if points < 10 * rate {
        return None;
    }
    // Per-second band means (0…1).
    let seconds: Vec<[f64; 3]> = (0..points / rate)
        .map(|s| {
            let mut sum = [0u64; 3];
            for i in s * rate..(s + 1) * rate {
                for (b, total) in sum.iter_mut().enumerate() {
                    *total += u64::from(d[4 * i + 1 + b]);
                }
            }
            sum.map(|v| v as f64 / rate as f64 / 255.0)
        })
        .collect();
    let level: Vec<f64> = seconds.iter().map(|b| (b[0] + b[1] + b[2]) / 3.0).collect();
    // Silence (intros, gaps) says nothing about the energy.
    let mut sounding: Vec<f64> = level.iter().copied().filter(|&l| l > 0.02).collect();
    if sounding.len() < 10 {
        return None;
    }
    sounding.sort_by(f64::total_cmp);
    let p75 = sounding[sounding.len() * 3 / 4];
    let loud = clamp01((p75 - 0.12) / 0.45);

    let max_bass = seconds.iter().map(|b| b[0]).fold(0.0, f64::max);
    let full = if max_bass > 0.0 {
        seconds.iter().filter(|b| b[0] >= 0.55 * max_bass).count() as f64 / seconds.len() as f64
    } else {
        0.0
    };

    let (hi, all) = seconds
        .iter()
        .fold((0.0, 0.0), |(h, a), b| (h + b[2], a + b[0] + b[1] + b[2]));
    let bright = if all > 0.0 {
        clamp01((hi / all - 0.1) / 0.3)
    } else {
        0.0
    };

    let tempo = bpm.map_or(0.5, |b| {
        // Half-time detections of fast tracks count double.
        let b = if b < 80.0 { b * 2.0 } else { b };
        clamp01((b - 90.0) / 60.0)
    });

    let score = 0.35 * loud + 0.25 * full + 0.15 * bright + 0.25 * tempo;
    Some((1.0 + (score * 9.0).round()).clamp(1.0, 10.0) as u8)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct EnergyReport {
    pub set: usize,
    /// Tracks without stored waveform (not analysed yet).
    pub not_analyzed: usize,
    /// Tracks that already had an energy (kept).
    pub kept: usize,
}

/// Estimates the energy of `ids` (all tracks when empty). With `overwrite`, values that are set
/// (also by hand) are replaced.
pub fn fill(lib: &Library, ids: &[TrackId], overwrite: bool) -> Result<EnergyReport> {
    let ids: Vec<TrackId> = if ids.is_empty() {
        lib.tracks()?.into_iter().map(|t| t.id).collect()
    } else {
        ids.to_vec()
    };
    lib.transaction(|lib| {
        let mut report = EnergyReport::default();
        for id in ids {
            let Some(mut t) = lib.track(id)? else {
                continue;
            };
            if t.energy.is_some() && !overwrite {
                report.kept += 1;
                continue;
            }
            match lib.waveform(id)?.and_then(|w| estimate(&w, t.bpm)) {
                Some(e) => {
                    if t.energy != Some(e) {
                        t.energy = Some(e);
                        lib.update_track(&t)?;
                    }
                    report.set += 1;
                }
                None => report.not_analyzed += 1,
            }
        }
        Ok(report)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `secs` seconds where every point has the given band levels.
    fn wave(secs: usize, f: impl Fn(usize) -> [u8; 3]) -> Waveform {
        let rate = DETAIL_POINTS_PER_SEC as usize;
        let mut detail = Vec::new();
        for i in 0..secs * rate {
            let [l, m, h] = f(i / rate);
            detail.extend_from_slice(&[l.max(m).max(h), l, m, h]);
        }
        Waveform {
            version: 1,
            overview: Vec::new(),
            detail,
        }
    }

    #[test]
    fn peak_time_beats_ambient() {
        let peak = wave(300, |_| [200, 170, 140]);
        let ambient = wave(300, |s| {
            if s % 60 < 50 {
                [30, 60, 20]
            } else {
                [5, 20, 5]
            }
        });
        let house = wave(300, |s| {
            if (120..180).contains(&s) {
                [20, 90, 60]
            } else {
                [150, 120, 80]
            }
        });
        let e_peak = estimate(&peak, Some(138.0)).unwrap();
        let e_house = estimate(&house, Some(124.0)).unwrap();
        let e_ambient = estimate(&ambient, Some(90.0)).unwrap();
        assert!(e_peak >= 8, "{e_peak}");
        assert!((4..=7).contains(&e_house), "{e_house}");
        assert!(e_ambient <= 3, "{e_ambient}");
        // Half-time BPM detection of a 140 BPM track.
        assert_eq!(estimate(&peak, Some(69.0)), estimate(&peak, Some(138.0)));
        assert_eq!(estimate(&wave(5, |_| [100, 100, 100]), Some(120.0)), None);
    }
}

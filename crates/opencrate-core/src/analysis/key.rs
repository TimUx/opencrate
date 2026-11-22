// SPDX-License-Identifier: GPL-3.0-or-later
//! Key detection: chromagram (55–2000 Hz, tuning-corrected) averaged over the track and
//! correlated with key profiles for all 24 keys.

use serde::{Deserialize, Serialize};

use super::spectrum::Spectrogram;
use crate::key::Key;

/// STFT size and hop for the chromagram at 22.05 kHz (2.7 Hz resolution, ~0.19 s hop).
pub const CHROMA_FRAME: usize = 8192;
pub const CHROMA_HOP: usize = 4096;

const F_MIN: f64 = 55.0;
const F_MAX: f64 = 2000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyProfile {
    /// Krumhansl & Kessler (1982) probe-tone ratings.
    KrumhanslKessler,
    /// Temperley (1999), "What's key for key?".
    #[default]
    Temperley,
}

impl KeyProfile {
    /// `(major, minor)` profile, index 0 = tonic.
    fn weights(self) -> ([f64; 12], [f64; 12]) {
        match self {
            KeyProfile::KrumhanslKessler => (
                [
                    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
                ],
                [
                    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
                ],
            ),
            KeyProfile::Temperley => (
                [5.0, 2.0, 3.5, 2.0, 4.5, 4.0, 2.0, 4.5, 2.0, 3.5, 1.5, 4.0],
                [5.0, 2.0, 3.5, 4.5, 2.0, 4.0, 2.0, 4.5, 3.5, 2.0, 1.5, 4.0],
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct KeyEstimate {
    pub key: Key,
    /// Correlation of the best key (−1…1).
    pub correlation: f64,
    /// Difference to the second-best key; small values mean an ambiguous result.
    pub margin: f64,
    /// Estimated tuning deviation from A = 440 Hz in cents.
    pub tuning_cents: f64,
}

/// Average chroma vector (index 0 = C) of a spectrogram, tuning-corrected.
pub fn chroma(spec: &Spectrogram, rate: u32) -> ([f64; 12], f64) {
    let hz = f64::from(rate) / spec.frame_size as f64;
    let lo = (F_MIN / hz).floor().max(1.0) as usize;
    let hi = ((F_MAX / hz).ceil() as usize).min(spec.bins - 1);

    // Mean magnitude spectrum, used to estimate the tuning from its peaks.
    let mut mean = vec![0f64; spec.bins];
    for t in 0..spec.frames {
        for (m, v) in mean.iter_mut().zip(spec.frame(t)) {
            *m += f64::from(*v);
        }
    }
    let tuning = estimate_tuning(&mean, lo, hi, hz);

    // Bin → (pitch class, weight); weight falls off towards the quarter tone.
    let map: Vec<(usize, f64)> = (lo..=hi)
        .map(|k| {
            let f = k as f64 * hz;
            let p = 69.0 + 12.0 * (f / 440.0).log2() - tuning / 100.0;
            let r = p.round();
            let w = (1.0 - 2.0 * (p - r).abs()).max(0.0);
            ((r as i64).rem_euclid(12) as usize, w)
        })
        .collect();

    let mut total = [0f64; 12];
    let frame_energy: Vec<f64> = (0..spec.frames)
        .map(|t| spec.frame(t)[lo..=hi].iter().map(|v| f64::from(*v)).sum())
        .collect();
    let loud = frame_energy.iter().cloned().fold(0.0, f64::max) * 0.01;
    for (t, &energy) in frame_energy.iter().enumerate() {
        if energy <= loud {
            continue; // silence / fades
        }
        let row = spec.frame(t);
        let mut c = [0f64; 12];
        for (k, (pc, w)) in (lo..=hi).zip(&map) {
            c[*pc] += w * f64::from(row[k]);
        }
        let sum: f64 = c.iter().sum();
        if sum > 0.0 {
            for (a, b) in total.iter_mut().zip(c) {
                *a += b / sum;
            }
        }
    }
    (total, tuning)
}

/// Tuning deviation in cents (−50…50) from the magnitude-weighted circular mean of the
/// fractional pitch of spectral peaks.
fn estimate_tuning(mean: &[f64], lo: usize, hi: usize, hz: f64) -> f64 {
    let max = mean[lo..=hi].iter().cloned().fold(0.0, f64::max);
    let (mut sx, mut sy) = (0.0, 0.0);
    for k in lo.max(1)..hi {
        let (a, b, c) = (mean[k - 1], mean[k], mean[k + 1]);
        if b < a || b <= c || b < 0.05 * max {
            continue;
        }
        let denom = a - 2.0 * b + c;
        let shift = if denom.abs() > 1e-12 {
            (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let f = (k as f64 + shift) * hz;
        let p = 69.0 + 12.0 * (f / 440.0).log2();
        let angle = 2.0 * std::f64::consts::PI * (p - p.round());
        sx += b * angle.cos();
        sy += b * angle.sin();
    }
    if sx == 0.0 && sy == 0.0 {
        return 0.0;
    }
    sy.atan2(sx) / (2.0 * std::f64::consts::PI) * 100.0
}

fn pearson(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let ma = a.iter().sum::<f64>() / 12.0;
    let mb = b.iter().sum::<f64>() / 12.0;
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        let (x, y) = (a[i] - ma, b[i] - mb);
        num += x * y;
        da += x * x;
        db += y * y;
    }
    if da == 0.0 || db == 0.0 {
        0.0
    } else {
        num / (da * db).sqrt()
    }
}

/// Best key for a chroma vector; `None` for an empty/flat chroma.
pub fn estimate(chroma: &[f64; 12], tuning_cents: f64, profile: KeyProfile) -> Option<KeyEstimate> {
    if chroma.iter().all(|v| *v == 0.0) {
        return None;
    }
    let (major, minor) = profile.weights();
    let mut scores: Vec<(f64, Key)> = Vec::with_capacity(24);
    for tonic in 0..12u8 {
        for (minor_key, w) in [(false, &major), (true, &minor)] {
            // Rotate the profile so that index `tonic` is its tonic.
            let mut rotated = [0f64; 12];
            for (i, r) in rotated.iter_mut().enumerate() {
                *r = w[(i + 12 - tonic as usize) % 12];
            }
            scores.push((
                pearson(chroma, &rotated),
                Key::from_pitch_class(tonic, minor_key),
            ));
        }
    }
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    Some(KeyEstimate {
        key: scores[0].1,
        correlation: scores[0].0,
        margin: scores[0].0 - scores[1].0,
        tuning_cents,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::spectrum::{CpuBackend, SpectrumBackend};
    use crate::analysis::{ANALYSIS_RATE, resample, synth};

    fn detect(signal: &[f32], profile: KeyProfile) -> KeyEstimate {
        let spec = CpuBackend
            .magnitudes(signal, CHROMA_FRAME, CHROMA_HOP)
            .unwrap();
        let (c, tuning) = chroma(&spec, ANALYSIS_RATE);
        estimate(&c, tuning, profile).unwrap()
    }

    #[test]
    fn detects_all_24_keys_from_chord_progressions() {
        // Krumhansl-Kessler tends to pick the parallel major for minor keys when tones carry
        // harmonics (the 5th partial reinforces the major third); it is kept as an option only.
        for (profile, max_wrong) in [
            (KeyProfile::Temperley, 0),
            (KeyProfile::KrumhanslKessler, 8),
        ] {
            let mut wrong = Vec::new();
            for pc in 0..12u8 {
                for minor in [false, true] {
                    let x = synth::chord_progression(pc, minor, 8.0, ANALYSIS_RATE);
                    let want = Key::from_pitch_class(pc, minor);
                    let got = detect(&x, profile);
                    if got.key != want {
                        wrong.push(format!("{want:?} → {:?} ({:.3})", got.key, got.margin));
                    }
                }
            }
            assert!(wrong.len() <= max_wrong, "{profile:?}: {wrong:#?}");
        }
    }

    #[test]
    fn corrects_detuned_recordings() {
        // A minor progression played 40 cents sharp: treat a 22.05 kHz rendering as if it were
        // sampled at a higher rate (faster playback = higher pitch).
        let x = synth::chord_progression(9, true, 16.0, ANALYSIS_RATE);
        let factor = 2f64.powf(40.0 / 1200.0);
        let rate_in = (f64::from(ANALYSIS_RATE) * factor).round() as u32;
        let sharp = resample::resample(&x, rate_in, ANALYSIS_RATE);
        let got = detect(&sharp, KeyProfile::Temperley);
        assert_eq!(got.key, Key::from_pitch_class(9, true));
        assert!(
            (got.tuning_cents - 40.0).abs() < 5.0,
            "{}",
            got.tuning_cents
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! Onset envelope (spectral flux), tempo (autocorrelation + phase-histogram refinement to
//! 0.01 BPM) and beatgrid phase (first beat, downbeat).

use super::spectrum::Spectrogram;

/// STFT size and hop for the onset envelope at 22.05 kHz (≈ 5.8 ms resolution).
pub const ONSET_FRAME: usize = 1024;
pub const ONSET_HOP: usize = 128;

/// Calibration (seconds) between the spectral-flux peak and the audible onset, measured with
/// click tracks (`tests::phase_is_accurate`).
const ONSET_LATENCY_SEC: f64 = 0.0144;

/// Phase-histogram resolution.
const BINS_PER_FRAME: f64 = 4.0;

/// Phase-histogram peak/mean below which the signal is considered beat-less.
const MIN_CONFIDENCE: f64 = 4.0;

/// Onset strength per STFT frame.
#[derive(Debug, Clone)]
pub struct Novelty {
    pub values: Vec<f32>,
    /// Low-frequency part (< 150 Hz) of the onset strength.
    pub low: Vec<f32>,
    /// Low-frequency energy (< 150 Hz) per frame, used for the downbeat.
    pub bass: Vec<f32>,
    /// Frames per second.
    pub fps: f64,
    /// Time of frame 0's onset reference.
    pub t0: f64,
}

impl Novelty {
    pub fn time(&self, frame: f64) -> f64 {
        self.t0 + frame / self.fps
    }
}

/// Number of log-spaced bands the spectrum is reduced to before the flux, so that bass and
/// treble contribute comparably (high frequencies have far more FFT bins).
const BANDS: usize = 24;
const BAND_MIN_HZ: f64 = 30.0;

pub fn novelty(spec: &Spectrogram, rate: u32) -> Novelty {
    let fps = f64::from(rate) / spec.hop as f64;
    let nyquist = f64::from(rate) / 2.0;
    let hz_per_bin = f64::from(rate) / spec.frame_size as f64;
    // Band edges (in bins), log-spaced from 30 Hz to Nyquist.
    let ratio = (nyquist / BAND_MIN_HZ).powf(1.0 / BANDS as f64);
    let mut edges: Vec<usize> = (0..=BANDS)
        .map(|b| ((BAND_MIN_HZ * ratio.powi(b as i32)) / hz_per_bin).round() as usize)
        .collect();
    edges[0] = 1;
    for i in 1..edges.len() {
        edges[i] = edges[i].max(edges[i - 1] + 1).min(spec.bins);
    }
    let low_bands = edges
        .iter()
        .take_while(|&&e| (e as f64) * hz_per_bin <= 150.0)
        .count()
        .max(1);

    let mut values = vec![0f32; spec.frames];
    let mut low = vec![0f32; spec.frames];
    let mut bass = vec![0f32; spec.frames];
    let bass_bins = edges[low_bands].max(2);
    let mut prev = [0f32; BANDS];
    let mut cur = [0f32; BANDS];
    for t in 0..spec.frames {
        let row = spec.frame(t);
        bass[t] = row[1..bass_bins.min(row.len())].iter().map(|m| m * m).sum();
        for (b, c) in cur.iter_mut().enumerate() {
            let (a, e) = (edges[b], edges[b + 1].max(edges[b] + 1).min(row.len()));
            let mean = if e > a {
                row[a..e].iter().sum::<f32>() / (e - a) as f32
            } else {
                0.0
            };
            *c = (1.0 + 100.0 * mean).ln();
        }
        if t > 0 {
            let mut sum = 0.0;
            let mut low_sum = 0.0;
            for (b, (c, p)) in cur.iter().zip(&prev).enumerate() {
                let d = (c - p).max(0.0);
                sum += d;
                if b < low_bands {
                    low_sum += d;
                }
            }
            values[t] = sum;
            low[t] = low_sum;
        }
        prev = cur;
    }
    let values = subtract_local_mean(&values, (0.25 * fps) as usize);
    let low = subtract_local_mean(&low, (0.25 * fps) as usize);
    Novelty {
        values,
        low,
        bass,
        fps,
        t0: (spec.frame_size as f64 / 2.0) / f64::from(rate) + ONSET_LATENCY_SEC,
    }
}

/// `max(0, x - local mean)` with a centred window of ±`half` frames.
fn subtract_local_mean(x: &[f32], half: usize) -> Vec<f32> {
    let mut prefix = Vec::with_capacity(x.len() + 1);
    prefix.push(0f64);
    for v in x {
        prefix.push(prefix.last().unwrap() + f64::from(*v));
    }
    (0..x.len())
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half + 1).min(x.len());
            let mean = (prefix[b] - prefix[a]) / (b - a) as f64;
            (f64::from(x[i]) - mean).max(0.0) as f32
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Rhythm {
    pub bpm: f64,
    /// First beat at or after 0 s.
    pub first_beat_sec: f64,
    /// Bar position of the first beat (1 = downbeat).
    pub beat_in_bar: u8,
    /// Peak-to-mean ratio of the phase histogram (higher = steadier beat); ≥ ~3 is reliable.
    pub confidence: f64,
}

/// Estimates tempo and grid. `None` when the signal has no rhythm (silence, ambient).
pub fn estimate(nov: &Novelty, bpm_min: f64, bpm_max: f64) -> Option<Rhythm> {
    let coarse = coarse_tempo(nov, bpm_min, bpm_max)?;
    // Refine: ±3 % in 0.1 steps, then ±0.15 in 0.01 steps.
    let mut best = (coarse, phase_histogram(nov, coarse));
    for (span, step) in [(coarse * 0.03, 0.1), (0.15, 0.01)] {
        let center = best.0;
        let n = (span / step).round() as i64;
        for i in -n..=n {
            let bpm = center + i as f64 * step;
            if bpm <= 0.0 {
                continue;
            }
            let h = phase_histogram(nov, bpm);
            if h.score > best.1.score {
                best = (bpm, h);
            }
        }
    }
    let (mut bpm, mut hist) = best;
    // Produced music almost always has an integer tempo: snap if it scores practically as well.
    let rounded = bpm.round();
    if (rounded - bpm).abs() < 0.05 {
        let h = phase_histogram(nov, rounded);
        if h.score >= 0.98 * hist.score {
            bpm = rounded;
            hist = h;
        }
    }
    tracing::debug!(bpm, confidence = hist.confidence, "tempo estimate");
    if hist.confidence < MIN_CONFIDENCE {
        return None;
    }
    let period = 60.0 / bpm;
    let mut first = nov.time(hist.phase_frames).rem_euclid(period);
    // The beat sits where the bass hits: if the off-beat has more low-frequency onsets
    // (hi-hat/snare dominated mixes), shift by half a period.
    if beat_strength(&nov.low, nov, bpm, first + period / 2.0)
        > beat_strength(&nov.low, nov, bpm, first)
    {
        first = (first + period / 2.0).rem_euclid(period);
    }
    let beat_in_bar = downbeat(nov, bpm, first);
    Some(Rhythm {
        bpm: (bpm * 100.0).round() / 100.0,
        first_beat_sec: first,
        beat_in_bar,
        confidence: hist.confidence,
    })
}

/// Tempo from the autocorrelation of the onset envelope, weighted towards 120 BPM, folded into
/// `[bpm_min, bpm_max]`.
fn coarse_tempo(nov: &Novelty, bpm_min: f64, bpm_max: f64) -> Option<f64> {
    let x = &nov.values;
    let lag_of = |bpm: f64| nov.fps * 60.0 / bpm;
    let lo = lag_of(220.0).floor().max(1.0) as usize;
    let hi = (lag_of(50.0).ceil() as usize).min(x.len().saturating_sub(1));
    if hi <= lo + 2 {
        return None;
    }
    let acf: Vec<f64> = (0..=hi + 1)
        .map(|lag| {
            if lag < lo.saturating_sub(1) {
                return 0.0;
            }
            x.iter()
                .zip(&x[lag.min(x.len())..])
                .map(|(a, b)| f64::from(*a) * f64::from(*b))
                .sum()
        })
        .collect();
    let weight = |lag: f64| {
        let bpm = nov.fps * 60.0 / lag;
        let o = (bpm / 120.0).log2() / 1.0;
        (-0.5 * o * o).exp()
    };
    let (mut best_lag, mut best) = (0usize, 0.0);
    for (lag, a) in acf.iter().enumerate().take(hi + 1).skip(lo) {
        let v = a * weight(lag as f64);
        if v > best {
            best = v;
            best_lag = lag;
        }
    }
    if best <= 0.0 {
        return None;
    }
    // Parabolic interpolation around the peak.
    let (a, b, c) = (acf[best_lag - 1], acf[best_lag], acf[best_lag + 1]);
    let denom = a - 2.0 * b + c;
    let shift = if denom.abs() > 1e-12 {
        (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let mut bpm = nov.fps * 60.0 / (best_lag as f64 + shift);
    while bpm < bpm_min && bpm * 2.0 <= bpm_max * 1.0001 {
        bpm *= 2.0;
    }
    while bpm > bpm_max && bpm / 2.0 >= bpm_min * 0.9999 {
        bpm /= 2.0;
    }
    // Octave decision when both tempos fit the range: the faster one wins if the bass also hits
    // on its extra beats (four-on-the-floor at 174 vs. kick/hat alternation at 87).
    let (slow, fast) = if bpm * 2.0 <= bpm_max {
        (bpm, bpm * 2.0)
    } else if bpm / 2.0 >= bpm_min {
        (bpm / 2.0, bpm)
    } else {
        return Some(bpm.clamp(bpm_min, bpm_max));
    };
    let low_acf = |bpm: f64| {
        let lag = (nov.fps * 60.0 / bpm).round() as usize;
        let l = &nov.low;
        if lag >= l.len() {
            return 0.0;
        }
        // Max over ±1 lag to tolerate rounding.
        (lag.saturating_sub(1)..=lag + 1)
            .map(|g| {
                l.iter()
                    .zip(&l[g.min(l.len())..])
                    .map(|(a, b)| f64::from(*a) * f64::from(*b))
                    .sum::<f64>()
            })
            .fold(0.0, f64::max)
    };
    let pick = if low_acf(fast) >= 0.5 * low_acf(slow) {
        fast
    } else {
        slow
    };
    Some(pick.clamp(bpm_min, bpm_max))
}

struct Histogram {
    score: f64,
    confidence: f64,
    /// Best phase in frames (0 ≤ phase < period).
    phase_frames: f64,
}

/// Folds the onset envelope onto one beat period and returns the sharpest peak.
fn phase_histogram(nov: &Novelty, bpm: f64) -> Histogram {
    let period = nov.fps * 60.0 / bpm;
    // Four bins per frame, then a Gaussian (σ = 1 frame) much wider than a bin, so the peak
    // height does not depend on where the true phase falls relative to the bins.
    let nbins = (period * BINS_PER_FRAME).round().max(16.0) as usize;
    let mut h = vec![0f64; nbins];
    let scale = nbins as f64 / period;
    for (t, v) in nov.values.iter().enumerate() {
        if *v <= 0.0 {
            continue;
        }
        let pos = (t as f64 % period) * scale;
        let i = pos.floor() as usize % nbins;
        let frac = pos - pos.floor();
        h[i] += f64::from(*v) * (1.0 - frac);
        h[(i + 1) % nbins] += f64::from(*v) * frac;
    }
    let sigma = BINS_PER_FRAME;
    let radius = (3.0 * sigma) as isize;
    let kernel: Vec<f64> = (-radius..=radius)
        .map(|d| (-0.5 * (d as f64 / sigma).powi(2)).exp())
        .collect();
    let smooth: Vec<f64> = (0..nbins as isize)
        .map(|i| {
            kernel
                .iter()
                .enumerate()
                .map(|(j, k)| k * h[(i + j as isize - radius).rem_euclid(nbins as isize) as usize])
                .sum()
        })
        .collect();
    let (bi, &peak) = smooth
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    let mean = smooth.iter().sum::<f64>() / nbins as f64;
    let (a, b, c) = (
        smooth[(bi + nbins - 1) % nbins],
        peak,
        smooth[(bi + 1) % nbins],
    );
    let denom = a - 2.0 * b + c;
    let shift = if denom.abs() > 1e-12 {
        (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    Histogram {
        score: peak,
        confidence: if mean > 0.0 { peak / mean } else { 0.0 },
        phase_frames: ((bi as f64 + shift) / scale).rem_euclid(period),
    }
}

/// Sum of `env` (± 2 frames) at the beat positions `first + k·period`.
fn beat_strength(env: &[f32], nov: &Novelty, bpm: f64, first: f64) -> f64 {
    let period = 60.0 / bpm;
    let mut sum = 0.0;
    let mut t = first;
    loop {
        let frame = ((t - nov.t0) * nov.fps).round();
        if frame >= env.len() as f64 {
            break;
        }
        if frame >= 0.0 {
            let f = frame as usize;
            sum += f64::from(
                env[f.saturating_sub(2)..(f + 3).min(env.len())]
                    .iter()
                    .fold(0f32, |m, v| m.max(*v)),
            );
        }
        t += period;
    }
    sum
}

/// Bar position of the first beat: the beat class (k mod 4) with the most bass energy in the
/// 100 ms after the beat is taken as the downbeat.
fn downbeat(nov: &Novelty, bpm: f64, first: f64) -> u8 {
    let period = 60.0 / bpm;
    let window = (0.1 * nov.fps).ceil() as usize;
    let mut sums = [0f64; 4];
    let mut k = 0usize;
    loop {
        let t = first + k as f64 * period;
        let frame = ((t - nov.t0) * nov.fps).round();
        if frame >= nov.bass.len() as f64 {
            break;
        }
        if frame >= 0.0 {
            let f = frame as usize;
            sums[k % 4] += nov.bass[f..(f + window).min(nov.bass.len())]
                .iter()
                .map(|v| f64::from(*v))
                .sum::<f64>();
        }
        k += 1;
    }
    let j = (0..4)
        .max_by(|&a, &b| sums[a].total_cmp(&sums[b]))
        .unwrap_or(0);
    ((4 - j) % 4) as u8 + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::spectrum::{CpuBackend, SpectrumBackend};
    use crate::analysis::{ANALYSIS_RATE, synth};

    fn analyse(signal: &[f32], min: f64, max: f64) -> Option<Rhythm> {
        let spec = CpuBackend
            .magnitudes(signal, ONSET_FRAME, ONSET_HOP)
            .unwrap();
        estimate(&novelty(&spec, ANALYSIS_RATE), min, max)
    }

    #[test]
    fn tempo_and_phase_of_drum_loops() {
        let cases = [
            (87.0, 0.21),
            (100.5, 0.05),
            (124.0, 0.37),
            (128.0, 1.10),
            (140.0, 0.0),
            (174.0, 0.33),
        ];
        let mut report = Vec::new();
        for (i, (bpm, first)) in cases.into_iter().enumerate() {
            let x = synth::drum_loop(bpm, first, 90.0, ANALYSIS_RATE, i as u64 + 1);
            let r = analyse(&x, 85.0, 175.0).expect("rhythm found");
            let period = 60.0 / bpm;
            let expected_first = first % period;
            let mut dphase = r.first_beat_sec - expected_first;
            dphase -= (dphase / period).round() * period;
            report.push(format!(
                "{bpm}: got {:.2} (conf {:.1}), phase error {:+.1} ms, bar {}",
                r.bpm,
                r.confidence,
                dphase * 1000.0,
                r.beat_in_bar
            ));
            assert!((r.bpm - bpm).abs() < 0.02, "{report:#?}");
            assert!(dphase.abs() < 0.005, "{report:#?}");
            // Beats before `first` that were skipped: first beat index k0 → bar position.
            let k0 = ((first - expected_first) / period).round() as i64;
            let expected_bar = ((-k0).rem_euclid(4) + 1) as u8;
            assert_eq!(r.beat_in_bar, expected_bar, "{report:#?}");
        }
        println!("{report:#?}");
    }

    #[test]
    fn silence_and_noise_have_no_rhythm() {
        assert!(analyse(&vec![0.0; 22_050 * 10], 85.0, 175.0).is_none());
        let mut n = synth::Noise::new(7);
        let noise: Vec<f32> = (0..22_050 * 20).map(|_| 0.3 * n.sample()).collect();
        let r = analyse(&noise, 85.0, 175.0);
        assert!(r.is_none(), "{r:?}");
    }
}

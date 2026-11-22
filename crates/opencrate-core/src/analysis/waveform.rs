// SPDX-License-Identifier: GPL-3.0-or-later
//! Three-band waveform for coloured display (bass / mids / highs like rekordbox or Mixo).
//!
//! Format version 1 (stored in [`Waveform`]): every point is 4 bytes
//! `[peak, low, mid, high]`, each `0..=255` linear in amplitude (255 = full scale).
//! `detail` has [`DETAIL_POINTS_PER_SEC`] points per second, `overview` [`OVERVIEW_POINTS`]
//! points for the whole track.

use std::f64::consts::PI;

use crate::model::Waveform;

pub const VERSION: u32 = 1;
pub const DETAIL_POINTS_PER_SEC: u32 = 150;
pub const OVERVIEW_POINTS: usize = 1000;
/// Crossover frequencies of the three bands.
pub const LOW_HZ: f64 = 200.0;
pub const HIGH_HZ: f64 = 2000.0;

/// RBJ cookbook biquad (transposed direct form II).
#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(lowpass: bool, freq: f64, rate: f64) -> Self {
        let w0 = 2.0 * PI * freq / rate;
        // Butterworth: Q = 1/√2 → alpha = sin(w0) / (2Q) = sin(w0) / √2.
        let alpha = w0.sin() / std::f64::consts::SQRT_2;
        let cos = w0.cos();
        let (b0, b1, b2) = if lowpass {
            ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0)
        } else {
            ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0)
        };
        let a0 = 1.0 + alpha;
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Float values of one point before quantisation.
#[derive(Clone, Copy, Default)]
struct Point {
    peak: f64,
    /// Mean squares of the bands.
    low: f64,
    mid: f64,
    high: f64,
}

fn quantize(v: f64) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

fn push(out: &mut Vec<u8>, p: &Point) {
    // RMS × √2 so that a full-scale sine reaches 255 like its peak.
    let band = |ms: f64| (2.0 * ms).sqrt();
    out.extend([
        quantize(p.peak),
        quantize(band(p.low)),
        quantize(band(p.mid)),
        quantize(band(p.high)),
    ]);
}

/// Computes the waveform of a mono signal.
pub fn compute(samples: &[f32], rate: u32) -> Waveform {
    let r = f64::from(rate);
    let mut lp = Biquad::new(true, LOW_HZ, r);
    let mut hp_mid = Biquad::new(false, LOW_HZ, r);
    let mut lp_mid = Biquad::new(true, HIGH_HZ, r);
    let mut hp = Biquad::new(false, HIGH_HZ, r);

    let per_point = (r / f64::from(DETAIL_POINTS_PER_SEC)).max(1.0);
    let n_points = ((samples.len() as f64) / per_point).ceil() as usize;
    let mut points = vec![Point::default(); n_points];
    let mut counts = vec![0u32; n_points];
    for (i, &s) in samples.iter().enumerate() {
        let x = f64::from(s);
        let low = lp.process(x);
        let mid = lp_mid.process(hp_mid.process(x));
        let high = hp.process(x);
        let p = &mut points[((i as f64) / per_point) as usize];
        p.peak = p.peak.max(x.abs());
        p.low += low * low;
        p.mid += mid * mid;
        p.high += high * high;
        counts[((i as f64) / per_point) as usize] += 1;
    }
    for (p, &c) in points.iter_mut().zip(&counts) {
        if c > 0 {
            let c = f64::from(c);
            p.low /= c;
            p.mid /= c;
            p.high /= c;
        }
    }

    let mut detail = Vec::with_capacity(n_points * 4);
    for p in &points {
        push(&mut detail, p);
    }
    let mut overview = Vec::with_capacity(OVERVIEW_POINTS * 4);
    if n_points > 0 {
        for o in 0..OVERVIEW_POINTS {
            let a = o * n_points / OVERVIEW_POINTS;
            let b = ((o + 1) * n_points / OVERVIEW_POINTS)
                .max(a + 1)
                .min(n_points);
            let mut agg = Point::default();
            for p in &points[a..b] {
                agg.peak = agg.peak.max(p.peak);
                agg.low += p.low;
                agg.mid += p.mid;
                agg.high += p.high;
            }
            let n = (b - a) as f64;
            agg.low /= n;
            agg.mid /= n;
            agg.high /= n;
            push(&mut overview, &agg);
        }
    }
    Waveform {
        version: VERSION,
        overview,
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, secs: f64, rate: u32) -> Vec<f32> {
        (0..(secs * f64::from(rate)) as usize)
            .map(|i| (0.8 * (2.0 * PI * freq * i as f64 / f64::from(rate)).sin()) as f32)
            .collect()
    }

    fn mean_point(data: &[u8]) -> [f64; 4] {
        let n = (data.len() / 4) as f64;
        let mut m = [0.0; 4];
        for p in data.chunks_exact(4).skip(10) {
            for i in 0..4 {
                m[i] += f64::from(p[i]);
            }
        }
        m.map(|v| v / (n - 10.0))
    }

    #[test]
    fn bands_separate_frequencies() {
        let rate = 22_050;
        for (freq, band) in [(60.0, 1), (700.0, 2), (6000.0, 3)] {
            let w = compute(&sine(freq, 4.0, rate), rate);
            assert_eq!(w.detail.len(), 4 * 600);
            assert_eq!(w.overview.len(), 4 * OVERVIEW_POINTS);
            let m = mean_point(&w.detail);
            assert!((m[0] - 0.8 * 255.0).abs() < 3.0, "{freq}: peak {m:?}");
            assert!(m[band] > 150.0, "{freq}: {m:?}");
            for other in (1..4).filter(|&b| b != band) {
                assert!(m[other] < 0.5 * m[band], "{freq}: {m:?}");
            }
        }
    }

    #[test]
    fn empty_signal() {
        let w = compute(&[], 22_050);
        assert!(w.detail.is_empty() && w.overview.is_empty());
    }
}

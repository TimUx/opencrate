// SPDX-License-Identifier: GPL-3.0-or-later
//! Streaming windowed-sinc resampler (polyphase, mono).
//!
//! Quality is tuned for analysis, not playback: ~20 output-sample half width, Blackman window,
//! cut-off at 90 % of the lower Nyquist frequency.

use std::f64::consts::PI;

/// Half width of the filter in output samples.
const HALF_WIDTH_OUT: f64 = 10.0;
/// Number of precomputed fractional phases when the ratio is not a small rational.
const MAX_PHASES: usize = 1024;

pub struct Resampler {
    /// Input samples per output sample.
    step_num: u64,
    step_den: u64,
    /// Filter taps per phase, `phases × taps`.
    table: Vec<f32>,
    phases: usize,
    taps: usize,
    /// Input history; `buf[0]` is input sample number `offset`.
    buf: Vec<f32>,
    offset: u64,
    /// Index of the next output sample.
    next_out: u64,
    passthrough: bool,
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        let g = gcd(u64::from(in_rate), u64::from(out_rate)).max(1);
        let (num, den) = (u64::from(in_rate) / g, u64::from(out_rate) / g);
        let ratio = f64::from(in_rate) / f64::from(out_rate);
        // Cut-off relative to the input sample rate (1.0 = input Nyquist).
        let fc = 0.9 * (1.0 / ratio).min(1.0);
        let half_in = (HALF_WIDTH_OUT * ratio.max(1.0)).ceil() as usize;
        let taps = 2 * half_in;
        let phases = if (den as usize) <= MAX_PHASES {
            den as usize
        } else {
            MAX_PHASES
        };
        let mut table = vec![0f32; phases * taps];
        for p in 0..phases {
            let frac = p as f64 / phases as f64;
            let mut sum = 0.0;
            for k in 0..taps {
                // Distance of tap k from the output position (in input samples).
                let x = k as f64 - (half_in as f64 - 1.0) - frac;
                let sinc = if x.abs() < 1e-12 {
                    1.0
                } else {
                    (PI * fc * x).sin() / (PI * fc * x)
                };
                let w = x / half_in as f64; // -1..1
                let blackman = if w.abs() >= 1.0 {
                    0.0
                } else {
                    0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos()
                };
                let v = fc * sinc * blackman;
                table[p * taps + k] = v as f32;
                sum += v;
            }
            // Unity DC gain for every phase.
            for k in 0..taps {
                table[p * taps + k] /= sum as f32;
            }
        }
        Self {
            step_num: num,
            step_den: den,
            table,
            phases,
            taps,
            buf: vec![0.0; half_in - 1],
            offset: 0,
            next_out: 0,
            passthrough: in_rate == out_rate,
        }
    }

    /// Feeds input samples and appends the produced output to `out`.
    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        self.buf.extend_from_slice(input);
        loop {
            // Output n sits at input position n * num / den (relative to the first real sample,
            // which is at buf index half_in - 1 because of the zero history).
            let pos_num = self.next_out * self.step_num;
            let base = pos_num / self.step_den;
            let rem = pos_num % self.step_den;
            // Tap 0 index in `buf` (history before it is never dropped, see below).
            let start = (base - self.offset) as usize;
            if start + self.taps > self.buf.len() {
                break;
            }
            let phase = if self.phases as u64 == self.step_den {
                rem as usize
            } else {
                ((rem as f64 / self.step_den as f64) * self.phases as f64) as usize % self.phases
            };
            let h = &self.table[phase * self.taps..(phase + 1) * self.taps];
            let x = &self.buf[start..start + self.taps];
            let v: f32 = h.iter().zip(x).map(|(a, b)| a * b).sum();
            out.push(v);
            self.next_out += 1;
        }
        // Drop input that no future output needs.
        let needed_from =
            (self.next_out * self.step_num / self.step_den) as i64 - self.offset as i64;
        if needed_from > 0 {
            let n = (needed_from as usize).min(self.buf.len());
            self.buf.drain(..n);
            self.offset += n as u64;
        }
    }

    /// Flushes the filter tail (pads with silence).
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        if self.passthrough {
            return;
        }
        let pad = vec![0.0; self.taps];
        self.push(&pad, out);
    }
}

/// Resamples a whole signal at once.
pub fn resample(input: &[f32], in_rate: u32, out_rate: u32) -> Vec<f32> {
    let mut r = Resampler::new(in_rate, out_rate);
    let expected = (input.len() as u64 * u64::from(out_rate) / u64::from(in_rate)) as usize;
    let mut out = Vec::with_capacity(expected + 64);
    r.push(input, &mut out);
    r.finish(&mut out);
    out.truncate(expected);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, rate: u32, secs: f64) -> Vec<f32> {
        (0..(f64::from(rate) * secs) as usize)
            .map(|i| (2.0 * PI * freq * i as f64 / f64::from(rate)).sin() as f32)
            .collect()
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    #[test]
    fn keeps_passband_and_timing() {
        for in_rate in [44_100, 48_000, 96_000, 44_056] {
            let x = sine(1000.0, in_rate, 1.0);
            let y = resample(&x, in_rate, 22_050);
            assert_eq!(y.len(), 22_050);
            let mid = &y[1000..21_000];
            assert!(
                (rms(mid) - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01,
                "{in_rate}: {}",
                rms(mid)
            );
            // Phase: compare with an ideal 1 kHz sine at 22.05 kHz.
            let ideal = sine(1000.0, 22_050, 1.0);
            let err: f64 = mid
                .iter()
                .zip(&ideal[1000..21_000])
                .map(|(a, b)| f64::from(a - b).abs())
                .fold(0.0, f64::max);
            assert!(err < 0.02, "{in_rate}: max error {err}");
        }
    }

    #[test]
    fn removes_aliasing_frequencies() {
        // 15 kHz is above the 11.025 kHz output Nyquist and must vanish.
        let x = sine(15_000.0, 44_100, 1.0);
        let y = resample(&x, 44_100, 22_050);
        assert!(rms(&y[1000..21_000]) < 0.01);
    }

    #[test]
    fn streaming_equals_one_shot() {
        let x = sine(440.0, 48_000, 0.5);
        let whole = resample(&x, 48_000, 22_050);
        let mut r = Resampler::new(48_000, 22_050);
        let mut out = Vec::new();
        for chunk in x.chunks(777) {
            r.push(chunk, &mut out);
        }
        r.finish(&mut out);
        out.truncate(whole.len());
        assert_eq!(out, whole);
    }
}

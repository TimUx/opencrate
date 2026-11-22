// SPDX-License-Identifier: GPL-3.0-or-later
//! Short-time Fourier transform (magnitude spectrogram) with exchangeable compute backends.
//!
//! The CPU backend uses rustfft (SIMD) and rayon; the GPU backend (feature `gpu`) runs a
//! batched FFT as wgpu compute shader. Both produce the same [`Spectrogram`].

use std::f32::consts::PI;
use std::sync::Arc;

use rayon::prelude::*;
use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;

use crate::Result;

/// Magnitudes `|X[k]|` of a Hann-windowed STFT; frame `t` covers samples `t*hop .. t*hop+frame`.
#[derive(Debug, Clone, PartialEq)]
pub struct Spectrogram {
    pub frames: usize,
    /// `frame_size / 2 + 1`
    pub bins: usize,
    pub frame_size: usize,
    pub hop: usize,
    /// Row-major `frames × bins`.
    pub data: Vec<f32>,
}

impl Spectrogram {
    pub fn frame(&self, t: usize) -> &[f32] {
        &self.data[t * self.bins..(t + 1) * self.bins]
    }

    /// Number of frames for a signal of `len` samples (at least one, zero-padded).
    pub fn frame_count(len: usize, frame: usize, hop: usize) -> usize {
        if len <= frame {
            1
        } else {
            1 + (len - frame).div_ceil(hop)
        }
    }
}

/// Hann window of length `n` (periodic).
pub fn hann(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos())
        .collect()
}

/// Copies frame `t` (zero-padded at the end of the signal) into `dst`, applying `window`.
pub(crate) fn windowed_frame(
    signal: &[f32],
    t: usize,
    hop: usize,
    window: &[f32],
    dst: &mut [f32],
) {
    let start = t * hop;
    for (i, (d, w)) in dst.iter_mut().zip(window).enumerate() {
        *d = signal.get(start + i).copied().unwrap_or(0.0) * w;
    }
}

pub trait SpectrumBackend: Send + Sync {
    /// Short description for logs and `opencrate analyze --bench`.
    fn name(&self) -> String;
    /// `frame` must be a power of two.
    fn magnitudes(&self, signal: &[f32], frame: usize, hop: usize) -> Result<Spectrogram>;
}

/// rustfft + rayon.
#[derive(Debug, Default, Clone, Copy)]
pub struct CpuBackend;

impl SpectrumBackend for CpuBackend {
    fn name(&self) -> String {
        format!("CPU (rustfft, {} threads)", rayon::current_num_threads())
    }

    fn magnitudes(&self, signal: &[f32], frame: usize, hop: usize) -> Result<Spectrogram> {
        assert!(frame.is_power_of_two() && hop > 0);
        let frames = Spectrogram::frame_count(signal.len(), frame, hop);
        let bins = frame / 2 + 1;
        let fft = FftPlanner::<f32>::new().plan_fft_forward(frame);
        let window = hann(frame);
        let mut data = vec![0f32; frames * bins];
        // Chunks of frames per task keep the per-task scratch allocation cheap.
        const CHUNK: usize = 64;
        data.par_chunks_mut(bins * CHUNK)
            .enumerate()
            .for_each(|(c, out)| {
                let fft = Arc::clone(&fft);
                let mut real = vec![0f32; frame];
                let mut buf = vec![Complex32::new(0.0, 0.0); frame];
                let mut scratch = vec![Complex32::new(0.0, 0.0); fft.get_inplace_scratch_len()];
                for (i, row) in out.chunks_mut(bins).enumerate() {
                    let t = c * CHUNK + i;
                    windowed_frame(signal, t, hop, &window, &mut real);
                    for (b, r) in buf.iter_mut().zip(&real) {
                        *b = Complex32::new(*r, 0.0);
                    }
                    fft.process_with_scratch(&mut buf, &mut scratch);
                    for (o, x) in row.iter_mut().zip(&buf) {
                        *o = x.norm();
                    }
                }
            });
        Ok(Spectrogram {
            frames,
            bins,
            frame_size: frame,
            hop,
            data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_peaks_in_the_right_bin() {
        let rate = 22_050.0;
        let f = 1000.0;
        let x: Vec<f32> = (0..22_050)
            .map(|i| (2.0 * PI * f * i as f32 / rate).sin())
            .collect();
        let s = CpuBackend.magnitudes(&x, 1024, 256).unwrap();
        assert_eq!(s.frames, Spectrogram::frame_count(x.len(), 1024, 256));
        let row = s.frame(10);
        let peak = row
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        let expected = (f * 1024.0 / rate).round() as usize;
        assert!(peak.abs_diff(expected) <= 1, "{peak} vs {expected}");
        // Hann window: amplitude 1 sine → peak ≈ N/4.
        assert!((row[peak] / 256.0 - 1.0).abs() < 0.2, "{}", row[peak]);
    }
}

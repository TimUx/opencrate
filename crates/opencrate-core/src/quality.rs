// SPDX-License-Identifier: GPL-3.0-or-later
//! Quality check of the audio files: broken, truncated, clipping or transcoded ("fake" quality).
//!
//! Every file is decoded completely at its own sample rate.
//! - **Transcoded:** lossy encoders cut off the highs with a steep low-pass filter (128 kbit/s MP3
//!   near 16 kHz, 320 kbit/s near 20 kHz). The averaged spectrum is searched for such an edge: a
//!   drop of at least 25 dB within one kHz above 11 kHz. A lossless file or a file tagged with
//!   256 kbit/s or more whose edge sits clearly below its class is reported – it was most likely
//!   made from a lower-quality source. Old recordings without highs can look the same, so this is
//!   a hint, not proof.
//! - **Clipping:** runs of three or more full-scale samples, reported from 30 per minute on.
//! - **Truncated:** the decoded audio is more than three seconds shorter than the file header says.
//! - **Decode errors:** packets that could not be decoded, or reading stopped early.
//!
//! Nothing is stored; the result is a report.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use rayon::prelude::*;
use rustfft::FftPlanner;
use rustfft::num_complex::Complex;
use serde::Serialize;

use crate::Result;
use crate::analysis::decode::{self, Inspection};
use crate::db::Library;
use crate::model::{Track, TrackId};

const FFT: usize = 8192;
const WINDOWS: usize = 48;
/// Smallest level drop (dB) that counts as an encoder low-pass edge.
const EDGE_DB: f32 = 25.0;
const CLIP_PER_MINUTE: f64 = 30.0;
const LOSSLESS: &[&str] = &["flac", "wav", "wave", "aif", "aiff", "alac"];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Issue {
    /// The file cannot be opened or decoded at all.
    Unreadable {
        error: String,
    },
    /// Packets were skipped or reading stopped early.
    DecodeErrors {
        packets: usize,
        stopped: bool,
    },
    Truncated {
        expected_sec: f64,
        decoded_sec: f64,
    },
    Clipping {
        runs: usize,
        per_minute: f64,
    },
    /// Spectral edge far below what the format or bitrate promises.
    Transcoded {
        cutoff_hz: u32,
        claimed: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackQuality {
    pub track_id: TrackId,
    /// Spectral edge; `None` = the spectrum reaches up to the top.
    pub cutoff_hz: Option<u32>,
    /// Highest sample level in dBFS.
    pub peak_db: Option<f32>,
    pub issues: Vec<Issue>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct QualityProgress {
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct QualityReport {
    pub checked: usize,
    /// Tracks skipped because their file is missing.
    pub missing: usize,
    /// Only tracks with at least one issue.
    pub tracks: Vec<TrackQuality>,
    pub cancelled: bool,
}

/// Frequency (Hz) of a steep low-pass edge in the averaged spectrum, if there is one.
pub fn spectral_cutoff(mono: &[f32], rate: u32) -> Option<u32> {
    if mono.len() < FFT * 4 || rate < 22_000 {
        return None;
    }
    let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT);
    let window = crate::analysis::spectrum::hann(FFT);
    let mut power = vec![0f64; FFT / 2];
    let mut used = 0;
    let step = (mono.len() - FFT) / WINDOWS;
    let mut buf = vec![Complex::new(0.0, 0.0); FFT];
    for w in 0..WINDOWS {
        let frame = &mono[w * step..w * step + FFT];
        let rms = (frame.iter().map(|x| x * x).sum::<f32>() / FFT as f32).sqrt();
        if rms < 0.01 {
            continue; // silence says nothing about the encoder
        }
        for (b, (&x, &h)) in buf.iter_mut().zip(frame.iter().zip(&window)) {
            *b = Complex::new(x * h, 0.0);
        }
        fft.process(&mut buf);
        for (p, c) in power.iter_mut().zip(&buf) {
            *p += f64::from(c.norm_sqr());
        }
        used += 1;
    }
    if used < 4 {
        return None;
    }
    // Level per 100 Hz band in dB.
    let hz_per_bin = f64::from(rate) / FFT as f64;
    let per_band = (100.0 / hz_per_bin).round().max(1.0) as usize;
    let bands: Vec<f32> = power
        .chunks(per_band)
        .map(|c| {
            let mean = c.iter().sum::<f64>() / c.len() as f64 / used as f64;
            (10.0 * mean.max(1e-15).log10()) as f32
        })
        .collect();
    let band_hz = per_band as f64 * hz_per_bin;
    let span = (1000.0 / band_hz).round() as usize; // one kHz in bands
    let start = (11_000.0 / band_hz) as usize;
    let mean = |s: &[f32]| s.iter().sum::<f32>() / s.len() as f32;
    let mut best: Option<(usize, f32)> = None;
    for i in start.max(span)..bands.len().saturating_sub(span) {
        let below = mean(&bands[i - span..i]);
        let above = mean(&bands[i..i + span]);
        let drop = below - above;
        if drop >= EDGE_DB && best.is_none_or(|b| drop > b.1) {
            best = Some((i, drop));
        }
    }
    // The steepest point lies in the middle of the falling slope; the edge starts where the level
    // first falls clearly below the plateau.
    let (i, _) = best?;
    let plateau = mean(&bands[i - span..i.saturating_sub(span / 2).max(i - span + 1)]);
    let edge = (i - span..=i)
        .find(|&k| bands[k] < plateau - 6.0)
        .unwrap_or(i);
    Some((edge as f64 * band_hz).round() as u32)
}

/// What the file promises, if its edge is clearly too low for that.
fn transcoded(t: &Track, cutoff: u32) -> Option<String> {
    let ext = Path::new(&t.path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if LOSSLESS.contains(&ext.as_str()) {
        return (cutoff < 19_500).then(|| "lossless".to_string());
    }
    match t.bitrate {
        Some(b) if b >= 256 && cutoff < 17_000 => Some(format!("{b} kbit/s")),
        _ => None,
    }
}

/// Checks one track's file.
pub fn check_track(t: &Track) -> TrackQuality {
    let mut q = TrackQuality {
        track_id: t.id,
        cutoff_hz: None,
        peak_db: None,
        issues: Vec::new(),
    };
    let ins: Inspection = match decode::inspect(Path::new(&t.path)) {
        Ok(i) => i,
        Err(e) => {
            q.issues.push(Issue::Unreadable {
                error: e.to_string(),
            });
            return q;
        }
    };
    if ins.bad_packets > 0 || ins.read_error.is_some() {
        q.issues.push(Issue::DecodeErrors {
            packets: ins.bad_packets,
            stopped: ins.read_error.is_some(),
        });
    }
    let decoded_sec = ins.mono.len() as f64 / f64::from(ins.rate);
    if let Some(expected) = t.duration_sec
        && decoded_sec < expected - 3.0
    {
        q.issues.push(Issue::Truncated {
            expected_sec: expected,
            decoded_sec,
        });
    }
    let minutes = (decoded_sec / 60.0).max(1.0 / 60.0);
    let per_minute = ins.clipped_runs as f64 / minutes;
    if per_minute >= CLIP_PER_MINUTE {
        q.issues.push(Issue::Clipping {
            runs: ins.clipped_runs,
            per_minute,
        });
    }
    q.peak_db = (ins.peak > 0.0).then(|| 20.0 * ins.peak.log10());
    q.cutoff_hz = spectral_cutoff(&ins.mono, ins.rate);
    if let Some(cutoff) = q.cutoff_hz
        && let Some(claimed) = transcoded(t, cutoff)
    {
        q.issues.push(Issue::Transcoded {
            cutoff_hz: cutoff,
            claimed,
        });
    }
    q
}

/// Checks the files of `ids` in parallel. Missing files are skipped.
pub fn check(
    lib: &Library,
    ids: &[TrackId],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&QualityProgress),
) -> Result<QualityReport> {
    let mut report = QualityReport::default();
    let mut tracks = Vec::with_capacity(ids.len());
    for &id in ids {
        match lib.track(id)? {
            Some(t) if !t.missing && Path::new(&t.path).is_file() => tracks.push(t),
            Some(_) => report.missing += 1,
            None => {}
        }
    }
    let total = tracks.len();
    let (tx, rx) = mpsc::channel::<TrackQuality>();
    std::thread::scope(|scope| {
        let list = &tracks;
        scope.spawn(move || {
            list.par_iter().for_each_with(tx, |tx, t| {
                if !cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(check_track(t));
                }
            });
        });
        for (done, q) in rx.iter().enumerate() {
            if !q.issues.is_empty() {
                report.tracks.push(q);
            }
            progress(&QualityProgress {
                done: done + 1,
                total,
            });
        }
    });
    report.checked = total;
    report.cancelled = cancel.load(Ordering::Relaxed);
    report.tracks.sort_by_key(|q| q.track_id);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    /// Sines every 50 Hz up to `top` Hz, 10 s at 44.1 kHz.
    fn signal(top: f32) -> Vec<f32> {
        let rate = 44_100.0;
        let freqs: Vec<f32> = (1..)
            .map(|k| k as f32 * 50.0 + 7.0)
            .take_while(|f| *f < top)
            .collect();
        let amp = 0.5 / (freqs.len() as f32).sqrt();
        (0..441_000)
            .map(|n| {
                let t = n as f32 / rate;
                freqs
                    .iter()
                    .enumerate()
                    .map(|(k, f)| (2.0 * PI * f * t + k as f32 * 1.3).sin())
                    .sum::<f32>()
                    * amp
            })
            .collect()
    }

    #[test]
    fn finds_a_low_pass_edge() {
        let cut = spectral_cutoff(&signal(16_000.0), 44_100).expect("edge");
        assert!((15_600..=16_200).contains(&cut), "{cut}");
        assert_eq!(spectral_cutoff(&signal(22_000.0), 44_100), None);
    }

    #[test]
    fn flags_by_format_and_bitrate() {
        let flac = Track::new("/a/x.FLAC");
        assert_eq!(transcoded(&flac, 16_000).as_deref(), Some("lossless"));
        assert_eq!(transcoded(&flac, 20_500), None);
        let mp3 = Track {
            bitrate: Some(320),
            ..Track::new("/a/x.mp3")
        };
        assert_eq!(transcoded(&mp3, 16_000).as_deref(), Some("320 kbit/s"));
        assert_eq!(transcoded(&mp3, 19_800), None);
        let low = Track {
            bitrate: Some(128),
            ..Track::new("/a/x.mp3")
        };
        assert_eq!(transcoded(&low, 16_000), None);
    }

    #[test]
    fn checks_real_files() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/audio");
        for name in ["loop_124_am.flac", "loop_124_am.mp3"] {
            let q = check_track(&Track::new(dir.join(name).to_string_lossy()));
            assert!(
                !q.issues
                    .iter()
                    .any(|i| matches!(i, Issue::Unreadable { .. })),
                "{name}: {q:?}"
            );
        }
        let broken = check_track(&Track::new("/nonexistent/file.mp3"));
        assert!(matches!(broken.issues[..], [Issue::Unreadable { .. }]));
    }
}

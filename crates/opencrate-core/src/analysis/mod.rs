// SPDX-License-Identifier: GPL-3.0-or-later
//! Track analysis: decoding, BPM, beatgrid, key and waveform – pure Rust, no external programs.
//!
//! Pipeline per track: decode (symphonia) → mono 22.05 kHz → two STFTs (onsets: 1024/128,
//! chroma: 8192/4096) on the selected [`SpectrumBackend`] (CPU or GPU) → spectral flux →
//! tempo/grid, chromagram → key; the waveform is computed from the samples directly.
//! Tracks are analysed in parallel with rayon; see [`analyze_tracks`].

pub mod decode;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod key;
pub mod resample;
pub mod rhythm;
pub mod spectrum;
pub mod synth;
pub mod waveform;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::db::Library;
use crate::model::{BeatMarker, Track, TrackId, Waveform};
pub use key::{KeyEstimate, KeyProfile};
pub use rhythm::Rhythm;
pub use spectrum::{CpuBackend, Spectrogram, SpectrumBackend};

/// Sample rate all analysis runs at.
pub const ANALYSIS_RATE: u32 = 22_050;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendChoice {
    /// The backend measured fastest for the STFT sizes used here. Currently the CPU: on an
    /// RTX 2060 vs. 6 CPU threads the spectra of a 6-minute track take 181 ms on the GPU and
    /// 55 ms on the CPU (transfer-bound; decoding dominates with ~640 ms anyway).
    /// See `docs/ANALYSIS.md`.
    #[default]
    Auto,
    Cpu,
    Gpu,
}

/// Creates the spectrum backend. `Gpu` fails when no adapter is available; `Auto` falls back.
pub fn backend(choice: BackendChoice) -> Result<Box<dyn SpectrumBackend>> {
    match choice {
        BackendChoice::Cpu => Ok(Box::new(CpuBackend)),
        #[cfg(feature = "gpu")]
        BackendChoice::Gpu => Ok(Box::new(gpu::GpuBackend::new()?)),
        #[cfg(not(feature = "gpu"))]
        BackendChoice::Gpu => Err(crate::Error::Invalid(
            "built without the `gpu` feature".into(),
        )),
        BackendChoice::Auto => Ok(Box::new(CpuBackend)),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisOptions {
    /// Tempo range; detected tempos are folded into it by halving/doubling.
    pub bpm_min: f64,
    pub bpm_max: f64,
    pub key_profile: KeyProfile,
    pub bpm: bool,
    pub key: bool,
    pub waveform: bool,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        Self {
            bpm_min: 85.0,
            bpm_max: 175.0,
            key_profile: KeyProfile::default(),
            bpm: true,
            key: true,
            waveform: true,
        }
    }
}

/// Milliseconds spent per stage.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Timings {
    pub decode_ms: f64,
    pub spectrum_ms: f64,
    pub rhythm_ms: f64,
    pub key_ms: f64,
    pub waveform_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Analysis {
    pub duration_sec: f64,
    pub source_rate: u32,
    pub channels: usize,
    pub rhythm: Option<Rhythm>,
    pub key: Option<KeyEstimate>,
    #[serde(skip)]
    pub waveform: Option<Waveform>,
    pub timings: Timings,
}

impl Analysis {
    /// Beatgrid as tempo markers (one marker: constant tempo).
    pub fn beat_markers(&self) -> Vec<BeatMarker> {
        self.rhythm
            .map(|r| {
                vec![BeatMarker {
                    position_sec: r.first_beat_sec,
                    bpm: r.bpm,
                    beat_in_bar: r.beat_in_bar,
                }]
            })
            .unwrap_or_default()
    }
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// Analyses a mono signal at [`ANALYSIS_RATE`].
pub fn analyze_samples(
    samples: &[f32],
    opts: &AnalysisOptions,
    backend: &dyn SpectrumBackend,
) -> Result<Analysis> {
    let mut timings = Timings::default();
    let mut rhythm = None;
    if opts.bpm {
        let t = Instant::now();
        let spec = backend.magnitudes(samples, rhythm::ONSET_FRAME, rhythm::ONSET_HOP)?;
        timings.spectrum_ms += ms(t);
        let t = Instant::now();
        rhythm = rhythm::estimate(
            &rhythm::novelty(&spec, ANALYSIS_RATE),
            opts.bpm_min,
            opts.bpm_max,
        );
        timings.rhythm_ms = ms(t);
    }
    let mut key = None;
    if opts.key {
        let t = Instant::now();
        let spec = backend.magnitudes(samples, key::CHROMA_FRAME, key::CHROMA_HOP)?;
        timings.spectrum_ms += ms(t);
        let t = Instant::now();
        let (chroma, tuning) = key::chroma(&spec, ANALYSIS_RATE);
        key = key::estimate(&chroma, tuning, opts.key_profile);
        timings.key_ms = ms(t);
    }
    let waveform = opts.waveform.then(|| {
        let t = Instant::now();
        let w = waveform::compute(samples, ANALYSIS_RATE);
        timings.waveform_ms = ms(t);
        w
    });
    Ok(Analysis {
        duration_sec: samples.len() as f64 / f64::from(ANALYSIS_RATE),
        source_rate: ANALYSIS_RATE,
        channels: 1,
        rhythm,
        key,
        waveform,
        timings,
    })
}

/// Decodes and analyses an audio file.
pub fn analyze_file(
    path: &Path,
    opts: &AnalysisOptions,
    backend: &dyn SpectrumBackend,
) -> Result<Analysis> {
    let t = Instant::now();
    let decoded = decode::decode_mono(path, ANALYSIS_RATE)?;
    let decode_ms = ms(t);
    let mut a = analyze_samples(&decoded.samples, opts, backend)?;
    a.timings.decode_ms = decode_ms;
    a.source_rate = decoded.source_rate;
    a.channels = decoded.channels;
    Ok(a)
}

/// What [`analyze_tracks`] may change in the library.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoreOptions {
    /// Replace existing BPM/grid and key (a locked BPM is never changed).
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnalysisProgress {
    pub done: usize,
    pub total: usize,
    pub path: PathBuf,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AnalysisReport {
    pub analyzed: usize,
    pub bpm_set: usize,
    pub key_set: usize,
    pub skipped_locked: usize,
    pub failed: Vec<(PathBuf, String)>,
    pub cancelled: bool,
}

/// Analyses tracks of the library in parallel and stores the results.
///
/// The database is only written from the calling thread; `progress` is called after each track.
/// Setting `cancel` stops before the next track (already analysed tracks are kept).
pub fn analyze_tracks(
    lib: &Library,
    ids: &[TrackId],
    opts: &AnalysisOptions,
    store: &StoreOptions,
    backend: &dyn SpectrumBackend,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&AnalysisProgress),
) -> Result<AnalysisReport> {
    let mut tracks = Vec::with_capacity(ids.len());
    for &id in ids {
        if let Some(t) = lib.track(id)? {
            tracks.push(t);
        }
    }
    let total = tracks.len();
    let mut report = AnalysisReport::default();
    let (tx, rx) = mpsc::channel::<(usize, Result<Analysis>)>();

    std::thread::scope(|scope| -> Result<()> {
        let tracks_ref = &tracks;
        scope.spawn(move || {
            tracks_ref
                .par_iter()
                .enumerate()
                .for_each_with(tx, |tx, (i, t)| {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let _ = tx.send((i, analyze_file(Path::new(&t.path), opts, backend)));
                });
        });
        for (done, (i, result)) in rx.iter().enumerate() {
            let track = &tracks[i];
            let error = match result {
                Ok(a) => {
                    store_result(lib, track, &a, store, &mut report)?;
                    None
                }
                Err(e) => {
                    report
                        .failed
                        .push((PathBuf::from(&track.path), e.to_string()));
                    Some(e.to_string())
                }
            };
            progress(&AnalysisProgress {
                done: done + 1,
                total,
                path: PathBuf::from(&track.path),
                error,
            });
        }
        Ok(())
    })?;
    report.cancelled = cancel.load(Ordering::Relaxed);
    Ok(report)
}

fn store_result(
    lib: &Library,
    track: &Track,
    a: &Analysis,
    store: &StoreOptions,
    report: &mut AnalysisReport,
) -> Result<()> {
    lib.transaction(|lib| {
        let mut t = lib.track(track.id)?.unwrap_or_else(|| track.clone());
        t.duration_sec = t.duration_sec.or(Some(a.duration_sec));
        t.samplerate = t.samplerate.or(Some(a.source_rate));
        t.missing = false;
        t.analyzed_at = Some(crate::db::now());
        if let Some(r) = a.rhythm {
            if t.bpm_locked {
                report.skipped_locked += 1;
            } else if store.overwrite || (t.bpm.is_none() && lib.beat_markers(t.id)?.is_empty()) {
                t.bpm = Some(r.bpm);
                lib.set_beat_markers(t.id, &a.beat_markers())?;
                report.bpm_set += 1;
            }
        }
        if let Some(k) = a.key {
            if store.overwrite || t.key.is_none() {
                t.key = Some(k.key);
                report.key_set += 1;
            }
        }
        if store.overwrite || t.energy.is_none() {
            if let Some(e) = a
                .waveform
                .as_ref()
                .and_then(|w| crate::energy::estimate(w, t.bpm))
            {
                t.energy = Some(e);
            }
        }
        lib.update_track(&t)?;
        if let Some(w) = &a.waveform {
            lib.set_waveform(t.id, w)?;
        }
        report.analyzed += 1;
        Ok(())
    })
}

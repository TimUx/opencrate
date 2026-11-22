// SPDX-License-Identifier: GPL-3.0-or-later
//! Analysis of real encoded files (`tests/fixtures/audio`, built by `make_fixtures.py`):
//! 12 s at 124 BPM, first beat (a downbeat) at 0.500 s, A minor.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use opencrate_core::Library;
use opencrate_core::analysis::{self, AnalysisOptions, CpuBackend, StoreOptions, decode, synth};
use opencrate_core::key::Key;
use opencrate_core::model::Track;

fn fixture(ext: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/audio")
        .join(format!("loop_124_am.{ext}"))
}

/// Phase error (seconds) of `first` against the true grid (124 BPM, beat at 0.5 s).
fn phase_error(first: f64) -> f64 {
    let period = 60.0 / 124.0;
    let d = first - 0.5;
    d - (d / period).round() * period
}

#[test]
fn analyses_every_codec() {
    let mut report = Vec::new();
    for ext in ["mp3", "flac", "m4a", "ogg"] {
        let a = analysis::analyze_file(&fixture(ext), &AnalysisOptions::default(), &CpuBackend)
            .unwrap_or_else(|e| panic!("{ext}: {e}"));
        let r = a.rhythm.unwrap_or_else(|| panic!("{ext}: no rhythm"));
        let k = a.key.unwrap_or_else(|| panic!("{ext}: no key"));
        report.push(format!(
            "{ext}: {:.3} s, {} Hz, {} ch, {:.2} BPM, phase {:+.1} ms, bar {}, key {}",
            a.duration_sec,
            a.source_rate,
            a.channels,
            r.bpm,
            phase_error(r.first_beat_sec) * 1000.0,
            r.beat_in_bar,
            k.key.format(opencrate_core::key::KeyNotation::Classic),
        ));
        assert_eq!((a.source_rate, a.channels), (44_100, 2), "{report:#?}");
        assert!((a.duration_sec - 12.0).abs() < 0.03, "{report:#?}");
        assert_eq!(r.bpm, 124.0, "{report:#?}");
        assert!(phase_error(r.first_beat_sec).abs() < 0.005, "{report:#?}");
        // First grid beat at ≥ 0 s is 0.016 s, the beat before the downbeat at 0.5 s.
        assert_eq!(r.beat_in_bar, 4, "{report:#?}");
        assert_eq!(k.key, "Am".parse::<Key>().unwrap(), "{report:#?}");
        assert!(a.waveform.as_ref().is_some_and(|w| !w.detail.is_empty()));
    }
    println!("{report:#?}");
}

/// Minimal 16-bit PCM WAV writer.
fn write_wav(path: &Path, samples: &[f32], rate: u32, channels: u16) {
    let mut data = Vec::with_capacity(samples.len() * 2 * channels as usize);
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        for _ in 0..channels {
            data.extend_from_slice(&v.to_le_bytes());
        }
    }
    let mut f = fs::File::create(path).unwrap();
    let block = 2 * channels as u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data.len() as u32).to_le_bytes())
        .unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&channels.to_le_bytes()).unwrap();
    f.write_all(&rate.to_le_bytes()).unwrap();
    f.write_all(&(rate * block).to_le_bytes()).unwrap();
    f.write_all(&(block as u16).to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
    f.write_all(&data).unwrap();
}

#[test]
fn reads_aac_priming_from_the_edit_list() {
    let skip = decode::mp4_priming_seconds(&fixture("m4a")).expect("edit list");
    assert!((skip - 1024.0 / 44_100.0).abs() < 1e-6, "{skip}");
    assert_eq!(decode::mp4_priming_seconds(&fixture("mp3")), None);
}

#[test]
fn decodes_48k_stereo_wav_to_22k_mono() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loop.wav");
    let x = synth::drum_loop(128.0, 0.25, 20.0, 48_000, 3);
    write_wav(&path, &x, 48_000, 2);
    let d = decode::decode_mono(&path, analysis::ANALYSIS_RATE).unwrap();
    assert_eq!((d.source_rate, d.channels, d.rate), (48_000, 2, 22_050));
    assert!((d.duration_sec() - 20.0).abs() < 0.001);
    let a = analysis::analyze_file(&path, &AnalysisOptions::default(), &CpuBackend).unwrap();
    let r = a.rhythm.unwrap();
    assert_eq!(r.bpm, 128.0);
    let period = 60.0 / 128.0;
    let d = r.first_beat_sec - 0.25;
    assert!((d - (d / period).round() * period).abs() < 0.005, "{r:?}");
}

#[test]
fn unsupported_files_fail_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("not-audio.mp3");
    fs::write(&path, b"definitely not audio").unwrap();
    assert!(analysis::analyze_file(&path, &AnalysisOptions::default(), &CpuBackend).is_err());
}

#[test]
fn stores_results_and_respects_locks() {
    let lib = Library::open_in_memory().unwrap();
    let add = |ext: &str, f: &dyn Fn(&mut Track)| {
        let mut t = Track::new(fixture(ext).to_string_lossy());
        f(&mut t);
        lib.insert_track(&t).unwrap()
    };
    let fresh = add("flac", &|_| {});
    let locked = add("mp3", &|t| {
        t.bpm = Some(123.0);
        t.bpm_locked = true;
    });
    let keyed = add("ogg", &|t| t.key = Some("C".parse().unwrap()));
    let broken = {
        let t = Track::new("/nonexistent/file.mp3");
        lib.insert_track(&t).unwrap()
    };

    let mut seen = 0;
    let report = analysis::analyze_tracks(
        &lib,
        &[fresh, locked, keyed, broken],
        &AnalysisOptions::default(),
        &StoreOptions::default(),
        &CpuBackend,
        &AtomicBool::new(false),
        &mut |p| {
            seen += 1;
            assert_eq!(p.total, 4);
        },
    )
    .unwrap();
    assert_eq!(seen, 4);
    assert_eq!(report.analyzed, 3);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.skipped_locked, 1);

    let t = lib.track(fresh).unwrap().unwrap();
    assert_eq!(t.bpm, Some(124.0));
    assert_eq!(t.key, Some("Am".parse().unwrap()));
    assert!(t.analyzed_at.is_some());
    assert_eq!(lib.beat_markers(fresh).unwrap().len(), 1);
    assert!(lib.waveform(fresh).unwrap().is_some());

    let l = lib.track(locked).unwrap().unwrap();
    assert_eq!(l.bpm, Some(123.0), "locked BPM untouched");
    assert!(lib.beat_markers(locked).unwrap().is_empty());

    let k = lib.track(keyed).unwrap().unwrap();
    assert_eq!(
        k.key,
        Some("C".parse().unwrap()),
        "existing key kept without overwrite"
    );

    analysis::analyze_tracks(
        &lib,
        &[keyed],
        &AnalysisOptions::default(),
        &StoreOptions { overwrite: true },
        &CpuBackend,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        lib.track(keyed).unwrap().unwrap().key,
        Some("Am".parse().unwrap())
    );
}

#[test]
fn cancel_before_start_analyses_nothing() {
    let lib = Library::open_in_memory().unwrap();
    let id = lib
        .insert_track(&Track::new(fixture("flac").to_string_lossy()))
        .unwrap();
    let report = analysis::analyze_tracks(
        &lib,
        &[id],
        &AnalysisOptions::default(),
        &StoreOptions::default(),
        &CpuBackend,
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap();
    assert!(report.cancelled);
    assert_eq!(report.analyzed, 0);
}

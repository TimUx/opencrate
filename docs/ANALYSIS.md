# Track analysis

Implementation: [`crates/opencrate-core/src/analysis/`](../crates/opencrate-core/src/analysis/).
Everything is pure Rust; no external programs are needed.

## Pipeline

1. **Decode** ([decode.rs](../crates/opencrate-core/src/analysis/decode.rs)): symphonia 0.6
   (MPL-2.0) reads MP3, FLAC, AAC/ALAC (MP4), Vorbis (OGG), WAV and AIFF.
   - All channels are mixed to mono.
   - A streaming polyphase windowed-sinc resampler brings the signal to 22.05 kHz
     ([resample.rs](../crates/opencrate-core/src/analysis/resample.rs)): Blackman window, cut-off at
     90 % of the lower Nyquist frequency.
   - MP3 encoder delay/padding is removed by symphonia (gapless).
   - For MP4/M4A, OpenCrate reads the edit list (`elst`) itself and drops the encoder priming
     (usually 1024 or 2112 samples, ~23–48 ms). Without that, AAC grids would be off by that much.
2. **Spectra** ([spectrum.rs](../crates/opencrate-core/src/analysis/spectrum.rs)): Hann-windowed
   STFT, 1024/128 (onsets, 5.8 ms hop) and 8192/4096 (chroma, 2.7 Hz resolution).
3. **Tempo and grid** ([rhythm.rs](../crates/opencrate-core/src/analysis/rhythm.rs)):
   - *Onset envelope*: the spectrum is reduced to 24 log-spaced bands (30 Hz – Nyquist), so that
     bass and treble weigh about the same. The envelope is the log-compressed positive spectral
     flux minus its local mean (±0.25 s).
   - *Coarse tempo*: autocorrelation over 50–220 BPM, weighted with a log-normal prior around
     120 BPM. The result is folded into the user range (default 85–175).
   - *Octave decision*: when the doubled tempo also fits the range, it is chosen if the bass
     envelope is periodic at that faster rate too (four-on-the-floor at 174 vs. kick/hat
     alternation at 87).
   - *Refinement*: the envelope is folded onto one beat period (phase histogram, 4 bins per frame,
     Gaussian smoothing σ = 1 frame). The sharpest peak is searched ±3 % in 0.1 BPM steps, then
     ±0.15 BPM in 0.01 steps. Over a whole track this resolves 0.01 BPM, because a wrong tempo
     smears the peak.
   - *Integer snapping*: if the nearest integer BPM is within 0.05 and scores ≥ 98 % of the best,
     it wins. Produced music almost always has an integer tempo.
   - *Phase*: taken from the histogram peak. If the off-beat has more bass onsets, the phase moves
     by half a period. A constant 14.4 ms latency between flux peak and onset is calibrated with
     click tracks.
   - *Downbeat*: the beat class (k mod 4) with the most bass energy in the 100 ms after the beat.
   - *No rhythm*: a peak-to-mean ratio below 4 counts as "no steady beat". Noise gives about 2.3,
     drum loops 14–24.
4. **Key** ([key.rs](../crates/opencrate-core/src/analysis/key.rs)):
   - Bins from 55–2000 Hz are mapped to pitch classes, with triangular weights around each
     semitone.
   - The tuning is estimated from the spectral peaks (circular mean of the cent deviation) and
     corrected.
   - Frames are normalised and summed; silent frames are skipped.
   - The summed chroma is correlated (Pearson) with all 24 rotations of the key profile.
     Temperley (1999) is the default. Krumhansl-Kessler is optional: with harmonic-rich sounds
     it tends to pick the parallel major for minor keys.
5. **Waveform** ([waveform.rs](../crates/opencrate-core/src/analysis/waveform.rs)):
   - Butterworth biquads at 200 Hz and 2 kHz split the signal into bass, mids and highs.
   - Every point stores `[peak, low, mid, high]` as `u8`. Band values are RMS × √2, so a
     full-scale sine reaches 255.
   - Detail: 150 points/s; overview: 1000 points. Format version 1 is stored in the `waveforms`
     table.

## Accuracy (tests)

| Test | Result |
|---|---|
| Drum loops 87 / 100.5 / 124 / 128 / 140 / 174 BPM, 90 s | tempo exact to 0.01, phase error ≤ 3.3 ms (mostly ~1 ms), downbeat correct |
| Encoded fixture (124 BPM, A minor) as MP3 / FLAC / M4A / OGG | 124.00 BPM, phase error 0.9–1.2 ms, A minor in every codec |
| 6-minute continuous MP3 | 124.00 BPM, correct phase and key |
| I–IV–V–I progressions in all 24 keys | 24/24 (Temperley) |
| A minor 40 cents sharp | detected as A minor, tuning +40 ± 5 cents |
| White noise / silence | no BPM |

Still missing: a reference list of real tracks (target: BPM error < 0.5, key hit rate
documented).

## Speed

Measured on the dev machine (6 CPU threads, RTX 2060, release build), 6-minute 320 kbit/s MP3:

| Stage | Time |
|---|---|
| Decode + resample | 640 ms |
| Spectra, CPU (rustfft, 6 threads) | 55 ms |
| Spectra, GPU (wgpu/Vulkan) | 181 ms |
| Tempo + grid | 85 ms |
| Key | 7 ms |
| Waveform | 59 ms |

The GPU backend is correct (max. relative difference to the CPU < 1e-4) but slower at these FFT
sizes. It is bound by memory traffic and the read-back of 160 MB of magnitudes; one global-memory
pass per FFT stage adds to that. `--backend auto` therefore uses the CPU. Making the GPU worthwhile
would need a shared-memory FFT, the flux computed on the GPU (read back 1 value per frame instead
of 513) and batches of several tracks; that is on the roadmap. The real throughput lever is
parallel decoding across tracks, which `analyze_tracks` already does.

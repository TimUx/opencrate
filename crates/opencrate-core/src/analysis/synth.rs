// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic test signals with known tempo and key (used by the tests and `opencrate analyze
//! --self-test`).

use std::f64::consts::PI;

/// Small deterministic PRNG (xorshift) so test signals are reproducible.
pub struct Noise(u64);

impl Noise {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    /// Uniform in -1..1.
    pub fn sample(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 / (1u64 << 23) as f32) - 1.0
    }
}

/// Kick drum at `t` seconds into `out`: decaying 55 Hz sine with a pitch sweep and a click.
fn add_kick(out: &mut [f32], rate: u32, t: f64, gain: f32) {
    let start = (t * f64::from(rate)).round() as usize;
    let len = (0.25 * f64::from(rate)) as usize;
    let mut phase = 0.0;
    for i in 0..len {
        let Some(o) = out.get_mut(start + i) else {
            break;
        };
        let s = i as f64 / f64::from(rate);
        let freq = 55.0 + 120.0 * (-s * 40.0).exp();
        phase += 2.0 * PI * freq / f64::from(rate);
        let env = (-s * 12.0).exp();
        let click = if i < 40 {
            0.6 * (1.0 - i as f64 / 40.0)
        } else {
            0.0
        };
        *o += gain * (env * phase.sin() + click) as f32;
    }
}

/// Short high-passed noise burst (hi-hat) at `t`.
fn add_hat(out: &mut [f32], rate: u32, t: f64, gain: f32, noise: &mut Noise) {
    let start = (t * f64::from(rate)).round() as usize;
    let len = (0.05 * f64::from(rate)) as usize;
    let mut prev = 0.0;
    for i in 0..len {
        let Some(o) = out.get_mut(start + i) else {
            break;
        };
        let n = noise.sample();
        let hp = n - prev; // crude high-pass
        prev = n;
        let env = (-(i as f32) / (0.01 * rate as f32)).exp();
        *o += gain * hp * env;
    }
}

/// Four-on-the-floor pattern: kick on every beat (louder on the downbeat), hi-hat on the
/// off-beats, a little background noise. First beat (a downbeat) at `first_beat` seconds.
pub fn drum_loop(bpm: f64, first_beat: f64, secs: f64, rate: u32, seed: u64) -> Vec<f32> {
    let mut out = vec![0f32; (secs * f64::from(rate)) as usize];
    let mut noise = Noise::new(seed);
    let period = 60.0 / bpm;
    let mut k = 0;
    loop {
        let t = first_beat + k as f64 * period;
        if t >= secs {
            break;
        }
        add_kick(&mut out, rate, t, if k % 4 == 0 { 0.8 } else { 0.55 });
        add_hat(&mut out, rate, t + period / 2.0, 0.25, &mut noise);
        k += 1;
    }
    for o in &mut out {
        *o += 0.01 * noise.sample();
    }
    out
}

/// Harmonic tone (6 partials, 1/n amplitudes) with a soft attack/release.
fn add_tone(out: &mut [f32], rate: u32, start: f64, dur: f64, freq: f64, gain: f64) {
    let a = (start * f64::from(rate)) as usize;
    let n = (dur * f64::from(rate)) as usize;
    for i in 0..n {
        let Some(o) = out.get_mut(a + i) else { break };
        let s = i as f64 / f64::from(rate);
        let env = (s / 0.02).min(1.0) * ((dur - s) / 0.05).clamp(0.0, 1.0);
        let mut v = 0.0;
        for h in 1..=6 {
            let f = freq * h as f64;
            if f < f64::from(rate) / 2.0 {
                v += (2.0 * PI * f * s).sin() / h as f64;
            }
        }
        *o += (gain * env * v) as f32;
    }
}

fn midi_freq(midi: i32) -> f64 {
    440.0 * 2f64.powf(f64::from(midi - 69) / 12.0)
}

/// Chord progression I–IV–V–I (minor: i–iv–v–i) in the key with tonic `pitch_class`
/// (0 = C), each chord `chord_secs` long with a bass note, repeated to `secs`.
pub fn chord_progression(pitch_class: u8, minor: bool, secs: f64, rate: u32) -> Vec<f32> {
    let mut out = vec![0f32; (secs * f64::from(rate)) as usize];
    let third = if minor { 3 } else { 4 };
    let chord_secs = 2.0;
    let tonic = 48 + i32::from(pitch_class); // C3 … B3
    let degrees = [0, 5, 7, 0];
    let mut t = 0.0;
    let mut i = 0;
    while t < secs {
        let root = tonic + degrees[i % 4];
        // Minor key: dominant stays minor (natural minor), as in most electronic music.
        let notes = [root, root + third, root + 7, root + 12];
        for n in notes {
            add_tone(&mut out, rate, t, chord_secs, midi_freq(n), 0.12);
        }
        add_tone(&mut out, rate, t, chord_secs, midi_freq(root - 12), 0.2);
        t += chord_secs;
        i += 1;
    }
    out
}

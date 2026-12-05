// SPDX-License-Identifier: GPL-3.0-or-later
//! Chromaprint fingerprints, as `fpcalc` prints them, for AcoustID lookups.

use std::path::Path;

use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};

use crate::analysis::decode::decode_mono;
use crate::{Error, Result};

/// Sample rate Chromaprint works at internally (no further resampling).
const RATE: u32 = 11_025;
/// AcoustID uses the first two minutes, like `fpcalc`.
const MAX_SECONDS: usize = 120;

#[derive(Debug, Clone, PartialEq)]
pub struct Fingerprint {
    /// Compressed fingerprint, base64 (URL-safe, no padding).
    pub fingerprint: String,
    /// Duration of the whole file in seconds.
    pub duration_sec: f64,
}

pub fn fingerprint(path: &Path) -> Result<Fingerprint> {
    let decoded = decode_mono(path, RATE)?;
    let duration_sec = decoded.duration_sec();
    let n = decoded.samples.len().min(MAX_SECONDS * RATE as usize);
    let samples: Vec<i16> = decoded.samples[..n]
        .iter()
        .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
        .collect();

    let config = Configuration::preset_test2();
    let mut printer = Fingerprinter::new(&config);
    printer
        .start(RATE, 1)
        .map_err(|e| Error::Invalid(format!("fingerprint: {e:?}")))?;
    printer.consume(&samples);
    printer.finish();
    let raw = printer.fingerprint();
    if raw.is_empty() {
        return Err(Error::Invalid("fingerprint: track too short".into()));
    }
    let compressed = FingerprintCompressor::from(&config).compress(raw);
    Ok(Fingerprint {
        fingerprint: base64_url(&compressed),
        duration_sec,
    })
}

/// Base64 with the URL-safe alphabet and without padding (the format `fpcalc` prints).
fn base64_url(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=chunk.len() {
            out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_url_alphabet() {
        assert_eq!(base64_url(b""), "");
        assert_eq!(base64_url(b"f"), "Zg");
        assert_eq!(base64_url(b"fo"), "Zm8");
        assert_eq!(base64_url(b"foo"), "Zm9v");
        assert_eq!(base64_url(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn fingerprint_of_fixture() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/audio/loop_124_am.flac");
        let fp = fingerprint(&path).unwrap();
        assert!((fp.duration_sec - 12.0).abs() < 0.2, "{}", fp.duration_sec);
        // Compressed fingerprints start with the algorithm byte (1 = TEST2) → "AQ…".
        assert!(fp.fingerprint.starts_with("AQ"), "{}", fp.fingerprint);
        assert!(fp.fingerprint.len() > 50);
        // Deterministic.
        assert_eq!(fingerprint(&path).unwrap(), fp);
    }
}

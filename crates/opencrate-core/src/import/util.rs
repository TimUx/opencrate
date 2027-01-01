// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the importers and exporters.

use std::io::Read;

use serde::Serialize;

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningKind {
    /// The audio file does not exist on this computer.
    MissingFile,
    /// An entry could not be read and was skipped.
    Skipped,
    /// A cue or marker type OpenCrate cannot represent was dropped.
    UnsupportedCue,
    /// A value was out of range and was ignored.
    InvalidValue,
    /// Export: the file path cannot be expressed on the target computer.
    UnmappablePath,
    /// Export: a copied file got a different name to avoid a collision.
    Renamed,
    /// Export: copying an audio file failed.
    CopyFailed,
}

/// A non-fatal problem found during import or export, shown in the wizards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Warning {
    pub kind: WarningKind,
    pub detail: String,
}

impl Warning {
    pub fn new(kind: WarningKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
}

/// Reads everything as text; invalid UTF-8 becomes U+FFFD. The XML reader rejects such input, and
/// one broken tag must not stop the import of a whole collection.
pub(crate) fn read_utf8_lossy(mut input: impl Read) -> Result<String> {
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

/// Leading 4-digit year of strings like `1987`, `1987-05-01`, `1987/5/1`.
pub(crate) fn parse_year(s: &str) -> Option<i32> {
    let digits: String = s.trim().chars().take_while(char::is_ascii_digit).collect();
    (digits.len() == 4).then(|| digits.parse().ok()).flatten()
}

/// Track number from `3`, `03`, `3/12`.
pub(crate) fn parse_track_no(s: &str) -> Option<u32> {
    s.trim()
        .split('/')
        .next()?
        .trim()
        .parse()
        .ok()
        .filter(|&n| n > 0)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Unix seconds from `YYYY-MM-DD`, `YYYY/M/D`, optionally followed by ` HH:MM:SS` or `THH:MM:SS`
/// (fractional seconds and a trailing `Z` are ignored; the time is taken as UTC).
pub(crate) fn parse_datetime(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, time) = match s.find([' ', 'T']) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let mut parts = date.split(['-', '/']);
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut secs = days_from_civil(y, m, d) * 86_400;
    if let Some(t) = time {
        let t = t.trim_end_matches('Z');
        let mut hms = t.split(':');
        let h: i64 = hms.next()?.parse().ok()?;
        let mi: i64 = hms.next().unwrap_or("0").parse().ok()?;
        let se: f64 = hms.next().unwrap_or("0").parse().ok()?;
        secs += h * 3600 + mi * 60 + se as i64;
    }
    Some(secs)
}

/// Converts a `file://` URL or plain path into a local path string (percent-decoded).
pub(crate) fn file_url_to_path(url: &str) -> String {
    let rest = url
        .strip_prefix("file://localhost")
        .or_else(|| url.strip_prefix("file://"))
        .unwrap_or(url);
    let decoded = percent_encoding::percent_decode_str(rest)
        .decode_utf8_lossy()
        .into_owned();
    // `file:///C:/Music/a.mp3` -> `C:/Music/a.mp3`
    let b = decoded.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        decoded[1..].to_string()
    } else {
        decoded
    }
}

/// `(year, month, day)` for days since 1970-01-01 (inverse of [`days_from_civil`]).
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_and_track_numbers() {
        assert_eq!(parse_year("1987"), Some(1987));
        assert_eq!(parse_year("1987-05-01"), Some(1987));
        assert_eq!(parse_year("87"), None);
        assert_eq!(parse_year(""), None);
        assert_eq!(parse_track_no("03/12"), Some(3));
        assert_eq!(parse_track_no("0"), None);
        assert_eq!(parse_track_no("x"), None);
    }

    #[test]
    fn datetimes() {
        assert_eq!(parse_datetime("1970-01-01"), Some(0));
        assert_eq!(parse_datetime("2000-03-01 00:00:00"), Some(951_868_800));
        assert_eq!(
            parse_datetime("2024-02-29T12:30:15.250Z"),
            Some(1_709_209_815)
        );
        assert_eq!(parse_datetime("2024/2/29"), Some(1_709_164_800));
        assert_eq!(parse_datetime("2024-13-01"), None);
        assert_eq!(parse_datetime("garbage"), None);
        for days in [-1, 0, 59, 11_016, 19_782, 30_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    #[test]
    fn file_urls() {
        assert_eq!(
            file_url_to_path("file://localhost/C:/Music/A%20B%C3%A4.mp3"),
            "C:/Music/A Bä.mp3"
        );
        assert_eq!(
            file_url_to_path("file://localhost/Users/dj/Music/a%23b.mp3"),
            "/Users/dj/Music/a#b.mp3"
        );
        assert_eq!(file_url_to_path("file:///home/dj/x.mp3"), "/home/dj/x.mp3");
        assert_eq!(file_url_to_path("/home/dj/x.mp3"), "/home/dj/x.mp3");
    }
}

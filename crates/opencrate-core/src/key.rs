// SPDX-License-Identifier: GPL-3.0-or-later
//! Musical keys.
//!
//! Internal representation: a number `0..=23`.
//! `0..=11` are the major keys C, C#/Db, D, … B; `12..=23` are the minor keys c, c#, … b
//! (same pitch-class order). This matches Traktor's `MUSICAL_KEY VALUE`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::Error;

/// A musical key (one of 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Key(u8);

/// How a key is presented to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyNotation {
    /// `C`, `F#m`, `Bb` …
    #[default]
    Classic,
    /// Mixed In Key's Camelot wheel: `8B`, `8A` …
    Camelot,
    /// Traktor's Open Key notation: `1d`, `1m` …
    OpenKey,
}

const SHARP_NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

impl Key {
    /// Creates a key from the internal number `0..=23`.
    pub fn new(value: u8) -> Option<Self> {
        (value < 24).then_some(Self(value))
    }

    /// Creates a key from a pitch class (`0` = C … `11` = B) and mode.
    pub fn from_pitch_class(pitch_class: u8, minor: bool) -> Self {
        Self(pitch_class % 12 + if minor { 12 } else { 0 })
    }

    pub fn value(self) -> u8 {
        self.0
    }

    pub fn pitch_class(self) -> u8 {
        self.0 % 12
    }

    pub fn is_minor(self) -> bool {
        self.0 >= 12
    }

    /// Camelot wheel position `1..=12` (`B` = major, `A` = minor).
    pub fn camelot_number(self) -> u8 {
        // Relative major shares the Camelot number with its minor key.
        let major_pc = if self.is_minor() {
            (self.pitch_class() + 3) % 12
        } else {
            self.pitch_class()
        };
        // Each step on the wheel is a fifth (7 semitones); C major sits at 8.
        (major_pc * 7 + 7) % 12 + 1
    }

    /// Open Key position `1..=12` (`d` = major, `m` = minor).
    pub fn open_key_number(self) -> u8 {
        (self.camelot_number() + 4) % 12 + 1
    }

    /// The relative major/minor key (same Camelot number, other letter).
    pub fn relative(self) -> Self {
        if self.is_minor() {
            Self::from_pitch_class(self.pitch_class() + 3, false)
        } else {
            Self::from_pitch_class(self.pitch_class() + 9, true)
        }
    }

    /// Keys that mix harmonically with this one: same key, relative key and ±1 on the Camelot wheel.
    pub fn harmonic_matches(self) -> [Self; 4] {
        let fifth_up = Self::from_pitch_class(self.pitch_class() + 7, self.is_minor());
        let fifth_down = Self::from_pitch_class(self.pitch_class() + 5, self.is_minor());
        [self, self.relative(), fifth_up, fifth_down]
    }

    pub fn format(self, notation: KeyNotation) -> String {
        match notation {
            KeyNotation::Classic => {
                let name = SHARP_NAMES[self.pitch_class() as usize];
                if self.is_minor() {
                    format!("{name}m")
                } else {
                    name.to_string()
                }
            }
            KeyNotation::Camelot => {
                format!(
                    "{}{}",
                    self.camelot_number(),
                    if self.is_minor() { 'A' } else { 'B' }
                )
            }
            KeyNotation::OpenKey => {
                format!(
                    "{}{}",
                    self.open_key_number(),
                    if self.is_minor() { 'm' } else { 'd' }
                )
            }
        }
    }

    fn from_camelot(number: u8, minor: bool) -> Option<Self> {
        if !(1..=12).contains(&number) {
            return None;
        }
        // Invert `camelot_number`: major pitch class = (number - 8) * 7 mod 12 (7 is its own inverse mod 12).
        let major_pc = ((number + 4) % 12) * 7 % 12;
        Some(if minor {
            Self::from_pitch_class(major_pc + 9, true)
        } else {
            Self::from_pitch_class(major_pc, false)
        })
    }
}

impl TryFrom<u8> for Key {
    type Error = Error;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value).ok_or_else(|| Error::InvalidKey(value.to_string()))
    }
}

impl From<Key> for u8 {
    fn from(key: Key) -> Self {
        key.0
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format(KeyNotation::Classic))
    }
}

impl FromStr for Key {
    type Err = Error;

    /// Parses classic (`Am`, `F#`, `Bbm`, `A minor`, `Eb maj`), Camelot (`8A`) and Open Key (`1m`).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || Error::InvalidKey(s.to_string());
        let t = s.trim();
        if t.is_empty() {
            return Err(err());
        }

        // Camelot / Open Key: number followed by a single letter.
        let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() {
            let number: u8 = digits.parse().map_err(|_| err())?;
            let suffix = &t[digits.len()..];
            let key = match suffix {
                "A" | "a" => Self::from_camelot(number, true),
                "B" | "b" => Self::from_camelot(number, false),
                "m" | "M" => Self::from_camelot((number + 6) % 12 + 1, true),
                "d" | "D" => Self::from_camelot((number + 6) % 12 + 1, false),
                _ => None,
            };
            return key.ok_or_else(err);
        }

        // Classic notation.
        let mut chars = t.chars();
        let letter = chars.next().ok_or_else(err)?.to_ascii_uppercase();
        let mut pc: i32 = match letter {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' | 'H' => 11,
            _ => return Err(err()),
        };
        let mut rest = chars.as_str();
        if let Some(r) = rest.strip_prefix(['#', '♯']) {
            pc += 1;
            rest = r;
        } else if let Some(r) = rest.strip_prefix(['b', '♭']) {
            pc -= 1;
            rest = r;
        }
        let mode = rest.trim().to_ascii_lowercase();
        let minor = match mode.as_str() {
            "" | "maj" | "major" | "dur" => false,
            "m" | "min" | "minor" | "moll" => true,
            _ => return Err(err()),
        };
        Ok(Self::from_pitch_class(pc.rem_euclid(12) as u8, minor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(s: &str) -> Key {
        s.parse().unwrap()
    }

    #[test]
    fn camelot_reference_points() {
        assert_eq!(k("C").format(KeyNotation::Camelot), "8B");
        assert_eq!(k("Am").format(KeyNotation::Camelot), "8A");
        assert_eq!(k("G").format(KeyNotation::Camelot), "9B");
        assert_eq!(k("Em").format(KeyNotation::Camelot), "9A");
        assert_eq!(k("B").format(KeyNotation::Camelot), "1B");
        assert_eq!(k("Abm").format(KeyNotation::Camelot), "1A");
        assert_eq!(k("F").format(KeyNotation::Camelot), "7B");
        assert_eq!(k("Db").format(KeyNotation::Camelot), "3B");
    }

    #[test]
    fn open_key_reference_points() {
        assert_eq!(k("C").format(KeyNotation::OpenKey), "1d");
        assert_eq!(k("Am").format(KeyNotation::OpenKey), "1m");
        assert_eq!(k("G").format(KeyNotation::OpenKey), "2d");
        assert_eq!(k("F").format(KeyNotation::OpenKey), "12d");
    }

    #[test]
    fn all_keys_roundtrip_through_every_notation() {
        for v in 0..24 {
            let key = Key::new(v).unwrap();
            for n in [
                KeyNotation::Classic,
                KeyNotation::Camelot,
                KeyNotation::OpenKey,
            ] {
                assert_eq!(k(&key.format(n)), key, "{key:?} via {n:?}");
            }
        }
    }

    #[test]
    fn parses_variants() {
        assert_eq!(k("A minor"), k("Am"));
        assert_eq!(k("H-Moll".replace('-', " ").as_str()), k("Bm"));
        assert_eq!(k("C#m"), k("Dbm"));
        assert_eq!(k("Cb"), k("B"));
        assert!("X".parse::<Key>().is_err());
        assert!("13A".parse::<Key>().is_err());
        assert!(Key::new(24).is_none());
    }

    #[test]
    fn relative_and_harmonic() {
        assert_eq!(k("C").relative(), k("Am"));
        assert_eq!(k("Am").relative(), k("C"));
        let m = k("8A").harmonic_matches();
        assert!(m.contains(&k("8B")) && m.contains(&k("7A")) && m.contains(&k("9A")));
    }

    #[test]
    fn internal_numbering_matches_traktor() {
        assert_eq!(k("C").value(), 0);
        assert_eq!(k("B").value(), 11);
        assert_eq!(k("Cm").value(), 12);
        assert_eq!(k("Bm").value(), 23);
    }
}

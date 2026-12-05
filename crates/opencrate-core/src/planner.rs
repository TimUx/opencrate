// SPDX-License-Identifier: GPL-3.0-or-later
//! Set planner: which track fits next? Candidates are ranked by key (Camelot wheel), tempo and
//! the wanted energy direction (up, hold, down).
//!
//! Score = 45 % key + 30 % tempo + 25 % energy, each 0…1:
//! - key: same 1, ±1 on the wheel or relative major/minor 0.9, +2 ("energy boost") 0.5, else 0;
//!   unknown 0.3.
//! - tempo: 1 at the same BPM, falling to 0 at `max_bpm_diff` percent (half/double tempo
//!   counts); tracks further away are left out. Unknown 0.3.
//! - energy: how well the step from the current track matches the direction; unknown 0.5.

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::db::Library;
use crate::key::Key;
use crate::model::{Track, TrackId};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    #[default]
    Hold,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyMatch {
    Same,
    Adjacent,
    Relative,
    Boost,
    Clash,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanOptions {
    #[serde(default)]
    pub direction: Direction,
    /// Tracks that are already in the set (never suggested).
    #[serde(default)]
    pub exclude: Vec<TrackId>,
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Percent; tracks further away in tempo are left out.
    #[serde(default = "default_bpm_diff")]
    pub max_bpm_diff: f64,
}

fn default_limit() -> usize {
    50
}

fn default_bpm_diff() -> f64 {
    8.0
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            direction: Direction::Hold,
            exclude: Vec::new(),
            limit: default_limit(),
            max_bpm_diff: default_bpm_diff(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub track_id: TrackId,
    /// 0…1
    pub score: f64,
    pub key_match: KeyMatch,
    /// Tempo difference in percent (after half/double tempo), signed.
    pub bpm_diff: Option<f64>,
    /// Energy of the candidate minus the current track's.
    pub energy_diff: Option<i8>,
}

pub fn key_match(from: Option<Key>, to: Option<Key>) -> KeyMatch {
    let (Some(a), Some(b)) = (from, to) else {
        return KeyMatch::Unknown;
    };
    let (na, nb) = (i32::from(a.camelot_number()), i32::from(b.camelot_number()));
    let step = (nb - na).rem_euclid(12);
    match (a.is_minor() == b.is_minor(), step) {
        (true, 0) => KeyMatch::Same,
        (true, 1 | 11) => KeyMatch::Adjacent,
        (false, 0) => KeyMatch::Relative,
        (true, 2) => KeyMatch::Boost,
        _ => KeyMatch::Clash,
    }
}

fn key_score(m: KeyMatch) -> f64 {
    match m {
        KeyMatch::Same => 1.0,
        KeyMatch::Adjacent | KeyMatch::Relative => 0.9,
        KeyMatch::Boost => 0.5,
        KeyMatch::Clash => 0.0,
        KeyMatch::Unknown => 0.3,
    }
}

/// Signed tempo difference in percent, choosing the closest of x0.5, x1, x2.
pub fn bpm_diff(from: f64, to: f64) -> f64 {
    [to, to * 2.0, to / 2.0]
        .into_iter()
        .map(|b| (b - from) / from * 100.0)
        .min_by(|x, y| x.abs().total_cmp(&y.abs()))
        .unwrap_or(f64::INFINITY)
}

fn energy_score(direction: Direction, diff: i8) -> f64 {
    let d = match direction {
        Direction::Up => diff,
        Direction::Down => -diff,
        Direction::Hold => return [1.0, 0.7, 0.3][usize::from(diff.unsigned_abs()).min(2)],
    };
    match d {
        1 | 2 => 1.0,
        0 => 0.6,
        3 => 0.5,
        _ if d > 3 => 0.2,
        _ => 0.1,
    }
}

/// Ranks `candidates` as next track after `from` (pure function, no database).
pub fn rank(from: &Track, candidates: &[Track], opts: &PlanOptions) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = candidates
        .iter()
        .filter(|t| t.id != from.id && !t.missing && !opts.exclude.contains(&t.id))
        .filter_map(|t| {
            let km = key_match(from.key, t.key);
            let diff = match (from.bpm, t.bpm) {
                (Some(a), Some(b)) if a > 0.0 && b > 0.0 => Some(bpm_diff(a, b)),
                _ => None,
            };
            let bpm = match diff {
                Some(d) if d.abs() > opts.max_bpm_diff => return None,
                Some(d) => 1.0 - d.abs() / opts.max_bpm_diff,
                None => 0.3,
            };
            let ediff = match (from.energy, t.energy) {
                (Some(a), Some(b)) => Some(b as i8 - a as i8),
                _ => None,
            };
            let energy = ediff.map_or(0.5, |d| energy_score(opts.direction, d));
            Some(Suggestion {
                track_id: t.id,
                score: 0.45 * key_score(km) + 0.3 * bpm + 0.25 * energy,
                key_match: km,
                bpm_diff: diff,
                energy_diff: ediff,
            })
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(opts.limit);
    out
}

/// Suggestions for the track after `from`.
pub fn suggest(lib: &Library, from: TrackId, opts: &PlanOptions) -> Result<Vec<Suggestion>> {
    let tracks = lib.tracks()?;
    let Some(current) = tracks.iter().find(|t| t.id == from) else {
        return Err(crate::Error::NotFound("track", from));
    };
    Ok(rank(current, &tracks, opts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: TrackId, bpm: f64, key: u8, energy: u8) -> Track {
        Track {
            id,
            bpm: Some(bpm),
            key: Key::new(key),
            energy: Some(energy),
            ..Track::new(format!("/m/{id}.mp3"))
        }
    }

    #[test]
    fn camelot_relations() {
        let am = Key::new(21).unwrap();
        let rel = am.relative();
        assert_eq!(key_match(Some(am), Some(am)), KeyMatch::Same);
        assert_eq!(key_match(Some(am), Some(rel)), KeyMatch::Relative);
        for k in (0..24).filter_map(Key::new) {
            let m = key_match(Some(am), Some(k));
            let step =
                (i32::from(k.camelot_number()) - i32::from(am.camelot_number())).rem_euclid(12);
            if k.is_minor() && (step == 1 || step == 11) {
                assert_eq!(m, KeyMatch::Adjacent, "{k:?}");
            }
            if k.is_minor() && step == 2 {
                assert_eq!(m, KeyMatch::Boost, "{k:?}");
            }
        }
        assert_eq!(key_match(None, Some(am)), KeyMatch::Unknown);
    }

    #[test]
    fn tempo_counts_half_and_double() {
        assert!((bpm_diff(124.0, 62.0)).abs() < 1e-9);
        assert!((bpm_diff(120.0, 126.0) - 5.0).abs() < 1e-9);
        assert!((bpm_diff(140.0, 70.7) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn ranking_follows_key_tempo_and_direction() {
        let am = 21u8;
        let rel = Key::new(am).unwrap().relative().value();
        let from = track(1, 124.0, am, 5);
        let candidates = vec![
            from.clone(),
            track(2, 124.0, am, 7),            // same key, up two
            track(3, 125.0, am, 5),            // same key, hold
            track(4, 124.0, rel, 3),           // relative, down two
            track(5, 140.0, am, 6),            // too fast
            track(6, 124.0, (am + 1) % 24, 5), // probably a clash
        ];
        let up = rank(
            &from,
            &candidates,
            &PlanOptions {
                direction: Direction::Up,
                ..Default::default()
            },
        );
        assert_eq!(up[0].track_id, 2);
        assert!(up.iter().all(|s| s.track_id != 1 && s.track_id != 5));
        let hold = rank(&from, &candidates, &PlanOptions::default());
        assert_eq!(hold[0].track_id, 3);
        let down = rank(
            &from,
            &candidates,
            &PlanOptions {
                direction: Direction::Down,
                exclude: vec![3],
                ..Default::default()
            },
        );
        assert_eq!(down[0].track_id, 4);
    }
}

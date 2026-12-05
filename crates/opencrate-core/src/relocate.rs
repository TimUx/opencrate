// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding moved or renamed audio files again.
//!
//! [`refresh_missing`] checks every track's file. [`search`] looks for missing tracks below a
//! folder – by file name, file size and, as a last resort, by artist/title in the file name with
//! the same duration – and only proposes; [`apply`] stores the new paths. Cues, beat grids, list
//! entries and everything else stay with the track, because only its path changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::db::Library;
use crate::import::folder::audio_files;
use crate::model::{Track, TrackId};

/// How a file was matched, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchReason {
    /// Same file name and size.
    NameAndSize,
    /// Same file name.
    Name,
    /// Same size and file type, other name.
    Size,
    /// Artist and title in the file name, same duration.
    Tags,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Relocation {
    pub track_id: TrackId,
    pub old_path: String,
    pub new_path: String,
    pub reason: MatchReason,
    /// Other files that would fit as well (same name in several folders).
    pub alternatives: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub track_id: TrackId,
    pub path: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct SearchProgress {
    /// Audio files found below the folder.
    pub files: usize,
    pub done: usize,
    pub total: usize,
}

/// Checks whether every track's file exists and updates the `missing` flags. Returns the number of
/// missing tracks.
pub fn refresh_missing(lib: &Library) -> Result<usize> {
    lib.transaction(|lib| {
        let mut missing = 0;
        for t in lib.tracks()? {
            let gone = !Path::new(&t.path).is_file();
            if gone != t.missing {
                lib.set_track_missing(t.id, gone)?;
            }
            missing += usize::from(gone);
        }
        Ok(missing)
    })
}

struct Candidate {
    path: PathBuf,
    name: String,
    stem: String,
    ext: String,
    size: Option<u64>,
}

/// Proposes new paths for the missing tracks among `ids` (all missing tracks when empty).
pub fn search(
    lib: &Library,
    ids: &[TrackId],
    folder: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(SearchProgress),
) -> Result<Vec<Relocation>> {
    let all = lib.tracks()?;
    let used: HashSet<&str> = all.iter().map(|t| t.path.as_str()).collect();
    let wanted: Vec<&Track> = all
        .iter()
        .filter(|t| (ids.is_empty() || ids.contains(&t.id)) && !Path::new(&t.path).is_file())
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }

    let files: Vec<Candidate> = audio_files(folder)
        .into_iter()
        .filter(|p| !used.contains(p.to_string_lossy().as_ref()))
        .map(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let stem = p
                .file_stem()
                .map(|n| normalize(&n.to_string_lossy()))
                .unwrap_or_default();
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let size = std::fs::metadata(&p).ok().map(|m| m.len());
            Candidate {
                path: p,
                name,
                stem,
                ext,
                size,
            }
        })
        .collect();
    let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        by_name.entry(&f.name).or_default().push(i);
        if let Some(s) = f.size.filter(|&s| s > 0) {
            by_size.entry(s).or_default().push(i);
        }
    }

    let mut taken: HashSet<usize> = HashSet::new();
    let mut out = Vec::new();
    for (n, t) in wanted.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        progress(SearchProgress {
            files: files.len(),
            done: n,
            total: wanted.len(),
        });
        let free = |v: &[usize]| -> Vec<usize> {
            v.iter().copied().filter(|i| !taken.contains(i)).collect()
        };
        let name = t.file_name().to_lowercase();
        let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");

        let mut found: Option<(MatchReason, Vec<usize>)> = None;
        let same_name = free(by_name.get(name.as_str()).map_or(&[][..], Vec::as_slice));
        if !same_name.is_empty() {
            let sized: Vec<usize> = same_name
                .iter()
                .copied()
                .filter(|&i| t.file_size.is_some() && files[i].size == t.file_size)
                .collect();
            found = Some(if sized.is_empty() {
                (MatchReason::Name, same_name)
            } else {
                (MatchReason::NameAndSize, sized)
            });
        }
        if found.is_none()
            && let Some(size) = t.file_size.filter(|&s| s > 0)
        {
            let same: Vec<usize> = free(by_size.get(&size).map_or(&[][..], Vec::as_slice))
                .into_iter()
                .filter(|&i| files[i].ext == ext)
                .collect();
            if !same.is_empty() {
                found = Some((MatchReason::Size, same));
            }
        }
        if found.is_none() && !t.title.trim().is_empty() {
            let title = normalize(&t.title);
            let artist = normalize(&t.artist);
            let same: Vec<usize> = (0..files.len())
                .filter(|i| !taken.contains(i))
                .filter(|&i| {
                    let s = &files[i].stem;
                    s.contains(&title) && (artist.is_empty() || s.contains(&artist))
                })
                .filter(|&i| same_duration(&files[i].path, t.duration_sec))
                .collect();
            if !same.is_empty() {
                found = Some((MatchReason::Tags, same));
            }
        }

        let Some((reason, mut matches)) = found else {
            continue;
        };
        // Prefer a file whose name still contains the old one, then the one whose folders look
        // most like the old location.
        let old_stem = normalize(name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s));
        matches.sort_by_key(|&i| {
            std::cmp::Reverse((
                !old_stem.is_empty() && files[i].stem.contains(&old_stem),
                common_tail(&t.path, &files[i].path),
            ))
        });
        let best = matches[0];
        taken.insert(best);
        out.push(Relocation {
            track_id: t.id,
            old_path: t.path.clone(),
            new_path: files[best].path.to_string_lossy().into_owned(),
            reason,
            alternatives: matches[1..]
                .iter()
                .map(|&i| files[i].path.to_string_lossy().into_owned())
                .collect(),
        });
    }
    progress(SearchProgress {
        files: files.len(),
        done: wanted.len(),
        total: wanted.len(),
    });
    Ok(out)
}

/// Lower case, letters and digits only, single spaces.
pub(crate) fn normalize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn same_duration(path: &Path, duration: Option<f64>) -> bool {
    use lofty::file::AudioFile;
    let Some(d) = duration else { return true };
    let opts = lofty::config::ParseOptions::new().read_tags(false);
    lofty::probe::Probe::open(path)
        .and_then(|p| p.options(opts).read())
        .map(|f| (f.properties().duration().as_secs_f64() - d).abs() <= 2.0)
        .unwrap_or(false)
}

/// Number of equal folder names, counted from the file backwards (case-insensitive).
fn common_tail(old: &str, new: &Path) -> usize {
    let old: Vec<String> = old
        .split(['/', '\\'])
        .rev()
        .skip(1)
        .map(str::to_lowercase)
        .collect();
    let new: Vec<String> = new
        .parent()
        .map(|p| {
            p.components()
                .rev()
                .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                .collect()
        })
        .unwrap_or_default();
    old.iter().zip(&new).take_while(|(a, b)| a == b).count()
}

/// Stores new paths (atomically). Paths that another track already uses are skipped. Returns the
/// number of tracks moved.
pub fn apply(lib: &Library, moves: &[Move]) -> Result<usize> {
    lib.transaction(|lib| {
        let mut n = 0;
        for m in moves {
            let Some(mut t) = lib.track(m.track_id)? else {
                continue;
            };
            if t.path == m.path || lib.track_by_path(&m.path)?.is_some() {
                continue;
            }
            let meta = std::fs::metadata(&m.path).ok();
            t.path = m.path.clone();
            t.missing = !meta.as_ref().is_some_and(std::fs::Metadata::is_file);
            if let Some(meta) = meta {
                t.file_size = Some(meta.len());
            }
            lib.update_track(&t)?;
            n += 1;
        }
        Ok(n)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/audio/loop_124_am.flac"
    );

    #[test]
    fn finds_moved_and_renamed_files() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("New");
        fs::create_dir_all(new.join("House")).unwrap();
        fs::create_dir_all(new.join("Old Stuff/House")).unwrap();
        fs::create_dir_all(new.join("Renamed")).unwrap();
        // a: moved (same name, twice; the one under ".../House" fits the old folders better)
        fs::copy(FIXTURE, new.join("House/a.flac")).unwrap();
        fs::copy(FIXTURE, new.join("Old Stuff/House/a.flac")).unwrap();
        // b: renamed, same size
        fs::copy(FIXTURE, new.join("Renamed/b renamed.flac")).unwrap();
        // c: renamed, other size, artist/title in the name
        fs::write(new.join("Renamed/pad.txt"), b"x").unwrap();
        let mut c_bytes = fs::read(FIXTURE).unwrap();
        c_bytes.extend_from_slice(&[0; 7]);
        fs::write(
            new.join("Renamed/01 - Some Artist - Great Tune (Edit).flac"),
            c_bytes,
        )
        .unwrap();

        let size = fs::metadata(FIXTURE).unwrap().len();
        let lib = Library::open_in_memory().unwrap();
        let mut ids = Vec::new();
        for (path, title, artist) in [
            ("/gone/Music/House/a.flac", "", ""),
            ("/gone/b.flac", "", ""),
            ("/gone/c.mp3", "Great Tune", "Some Artist"),
            ("/gone/d.flac", "Nowhere", ""),
        ] {
            let mut t = Track::new(path);
            t.title = title.into();
            t.artist = artist.into();
            // c and d have other sizes than the copies of the fixture.
            t.file_size = Some(match path {
                "/gone/c.mp3" => 1,
                "/gone/d.flac" => size + 1,
                _ => size,
            });
            t.duration_sec = Some(12.0);
            ids.push(lib.insert_track(&t).unwrap());
        }
        assert_eq!(refresh_missing(&lib).unwrap(), 4);
        assert!(lib.track(ids[0]).unwrap().unwrap().missing);

        let cancel = AtomicBool::new(false);
        let found = search(&lib, &[], &new, &cancel, &mut |_| {}).unwrap();
        let got: Vec<(TrackId, String, MatchReason, usize)> = found
            .iter()
            .map(|r| {
                let rel = Path::new(&r.new_path)
                    .strip_prefix(&new)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                (r.track_id, rel, r.reason, r.alternatives.len())
            })
            .collect();
        assert_eq!(
            got,
            [
                (ids[0], "House/a.flac".into(), MatchReason::NameAndSize, 1),
                (
                    ids[1],
                    "Renamed/b renamed.flac".into(),
                    MatchReason::Size,
                    1
                ),
                (
                    ids[2],
                    "Renamed/01 - Some Artist - Great Tune (Edit).flac".into(),
                    MatchReason::Tags,
                    0
                ),
            ]
        );

        let moves: Vec<Move> = found
            .iter()
            .map(|r| Move {
                track_id: r.track_id,
                path: r.new_path.clone(),
            })
            .collect();
        assert_eq!(apply(&lib, &moves).unwrap(), 3);
        let a = lib.track(ids[0]).unwrap().unwrap();
        assert!(!a.missing && a.path.ends_with("House/a.flac"));
        assert_eq!(refresh_missing(&lib).unwrap(), 1);
        // A path in use is not given to a second track.
        assert_eq!(
            apply(
                &lib,
                &[Move {
                    track_id: ids[3],
                    path: a.path.clone()
                }]
            )
            .unwrap(),
            0
        );
    }
}

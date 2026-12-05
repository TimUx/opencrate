// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding the same song twice in the library and merging the copies into one track.
//!
//! Two tracks are duplicates when artist and title match (case, punctuation and spacing ignored)
//! and their lengths differ by at most two seconds, or when they are copies of the same file
//! (same file name and size in different folders). Different mixes of a song have different
//! lengths, so they stay apart.
//!
//! [`merge`] keeps one track and removes the others from the library (never their files): list
//! entries point to the kept track afterwards, its empty fields are filled from the copies, the
//! best rating wins, and cues, beat grid and waveform are taken over when the kept track has none.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::db::Library;
use crate::model::{Track, TrackId};
use crate::relocate::normalize;
use crate::{Error, Result};

/// Largest length difference (seconds) between duplicates.
const MAX_LENGTH_DIFF: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateReason {
    /// Same file name and size.
    SameFile,
    /// Same artist, title and length.
    SameTags,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DuplicateGroup {
    pub reason: DuplicateReason,
    /// The proposed track to keep (the one with the most data), followed by the others.
    pub tracks: Vec<TrackId>,
}

/// Merge request: keep `keep`, fold `remove` into it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Merge {
    pub keep: TrackId,
    pub remove: Vec<TrackId>,
}

struct Union(Vec<usize>);

impl Union {
    fn find(&mut self, i: usize) -> usize {
        let p = self.0[i];
        if p == i {
            return i;
        }
        let r = self.find(p);
        self.0[i] = r;
        r
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[b.max(a)] = a.min(b);
        }
    }
}

fn same_length(a: &Track, b: &Track) -> bool {
    match (a.duration_sec, b.duration_sec) {
        (Some(x), Some(y)) => (x - y).abs() <= MAX_LENGTH_DIFF,
        // Without a length, matching tags alone are too weak.
        _ => false,
    }
}

/// How much work went into a track; the richest copy is proposed for keeping.
fn richness(lib: &Library, t: &Track) -> Result<(bool, usize, bool, u8, u32)> {
    let cues = lib.cues(t.id)?.len();
    Ok((
        !t.missing,
        cues,
        t.analyzed_at.is_some(),
        t.rating,
        t.bitrate.unwrap_or(0),
    ))
}

/// All groups of duplicates, each sorted with the proposed track to keep first.
pub fn find(lib: &Library) -> Result<Vec<DuplicateGroup>> {
    let tracks = lib.tracks()?;
    let n = tracks.len();
    let mut union = Union((0..n).collect());
    let mut by_file = vec![false; n];

    let mut files: HashMap<(String, u64), Vec<usize>> = HashMap::new();
    let mut tags: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (i, t) in tracks.iter().enumerate() {
        if let Some(size) = t.file_size.filter(|s| *s > 0) {
            files
                .entry((t.file_name().to_lowercase(), size))
                .or_default()
                .push(i);
        }
        let (artist, title) = (normalize(&t.artist), normalize(&t.title));
        if !artist.is_empty() && !title.is_empty() {
            tags.entry((artist, title)).or_default().push(i);
        }
    }
    for list in files.values().filter(|l| l.len() > 1) {
        for &i in list {
            by_file[i] = true;
            union.join(list[0], i);
        }
    }
    for list in tags.values().filter(|l| l.len() > 1) {
        for (k, &i) in list.iter().enumerate() {
            for &j in &list[k + 1..] {
                if same_length(&tracks[i], &tracks[j]) {
                    union.join(i, j);
                }
            }
        }
    }

    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let root = union.find(i);
        groups.entry(root).or_default().push(i);
    }
    let mut out = Vec::new();
    for members in groups.into_values().filter(|m| m.len() > 1) {
        let mut ranked = Vec::with_capacity(members.len());
        for &i in &members {
            ranked.push((richness(lib, &tracks[i])?, i));
        }
        // Richest first; ties keep the older track (lower id).
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(tracks[a.1].id.cmp(&tracks[b.1].id)));
        let reason = if members.iter().all(|&i| by_file[i]) {
            DuplicateReason::SameFile
        } else {
            DuplicateReason::SameTags
        };
        out.push(DuplicateGroup {
            reason,
            tracks: ranked.iter().map(|r| tracks[r.1].id).collect(),
        });
    }
    // Stable order for the UI: by the kept track's artist and title.
    let index: HashMap<TrackId, &Track> = tracks.iter().map(|t| (t.id, t)).collect();
    out.sort_by_cached_key(|g| {
        let t = index[&g.tracks[0]];
        (t.artist.to_lowercase(), t.title.to_lowercase(), t.id)
    });
    Ok(out)
}

fn fill(target: &mut String, from: &str) {
    if target.trim().is_empty() && !from.trim().is_empty() {
        *target = from.to_string();
    }
}

/// Folds `m.remove` into `m.keep` (see the module docs). Returns the number of removed tracks.
fn merge_one(lib: &Library, m: &Merge) -> Result<usize> {
    let mut keep = lib.track(m.keep)?.ok_or(Error::NotFound("track", m.keep))?;
    let mut others = Vec::new();
    for &id in m.remove.iter().filter(|&&id| id != m.keep) {
        if let Some(t) = lib.track(id)? {
            others.push(t);
        }
    }
    if others.is_empty() {
        return Ok(0);
    }

    // Metadata: fill gaps, best rating.
    for o in &others {
        fill(&mut keep.title, &o.title);
        fill(&mut keep.artist, &o.artist);
        fill(&mut keep.album, &o.album);
        fill(&mut keep.genre, &o.genre);
        fill(&mut keep.comment, &o.comment);
        keep.year = keep.year.or(o.year);
        keep.track_no = keep.track_no.or(o.track_no);
        keep.key = keep.key.or(o.key);
        keep.color = keep.color.or(o.color);
        keep.rating = keep.rating.max(o.rating);
        keep.date_added = keep.date_added.min(o.date_added);
    }

    // Cues: from the copy with the most cues, when the kept track has none.
    if lib.cues(keep.id)?.is_empty() {
        let mut best: Option<Vec<_>> = None;
        for o in &others {
            let cues = lib.cues(o.id)?;
            if cues.len() > best.as_ref().map_or(0, Vec::len) {
                best = Some(cues);
            }
        }
        if let Some(cues) = best {
            lib.set_cues(keep.id, &cues)?;
        }
    }

    // Beat grid, BPM and waveform: from an analysed copy of the same length.
    if lib.beat_markers(keep.id)?.is_empty() {
        for o in &others {
            let same = matches!((keep.duration_sec, o.duration_sec), (Some(a), Some(b)) if (a - b).abs() < 0.5);
            let markers = lib.beat_markers(o.id)?;
            if !same || markers.is_empty() {
                continue;
            }
            lib.set_beat_markers(keep.id, &markers)?;
            keep.bpm = keep.bpm.or(o.bpm);
            keep.bpm_locked |= o.bpm_locked;
            keep.analyzed_at = keep.analyzed_at.or(o.analyzed_at);
            if lib.waveform(keep.id)?.is_none() {
                if let Some(w) = lib.waveform(o.id)? {
                    lib.set_waveform(keep.id, &w)?;
                }
            }
            break;
        }
    }
    keep.bpm = keep.bpm.or_else(|| others.iter().find_map(|o| o.bpm));
    lib.update_track(&keep)?;

    // List entries point to the kept track (crates drop the then doubled entry).
    let ids: Vec<TrackId> = others.iter().map(|o| o.id).collect();
    let mut nodes = Vec::new();
    for &id in &ids {
        for node in lib.nodes_containing(id)? {
            if !nodes.contains(&node.id) {
                nodes.push(node.id);
            }
        }
    }
    for node in nodes {
        let list: Vec<TrackId> = lib
            .node_tracks(node)?
            .into_iter()
            .map(|t| if ids.contains(&t) { keep.id } else { t })
            .collect();
        lib.set_node_tracks(node, &list)?;
    }

    // Origins move along, so a re-import updates the kept track instead of adding the copy again.
    for &id in &ids {
        lib.connection().execute(
            "UPDATE track_sources SET track_id = ?1 WHERE track_id = ?2",
            [keep.id, id],
        )?;
        lib.delete_track(id)?;
    }
    Ok(ids.len())
}

/// Merges every group (atomically). Returns the number of tracks removed from the library.
pub fn merge(lib: &Library, merges: &[Merge]) -> Result<usize> {
    lib.transaction(|lib| {
        let mut removed = 0;
        for m in merges {
            removed += merge_one(lib, m)?;
        }
        Ok(removed)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BeatMarker, Cue, NodeKind};

    fn add(lib: &Library, path: &str, artist: &str, title: &str, secs: f64, size: u64) -> TrackId {
        lib.insert_track(&Track {
            artist: artist.into(),
            title: title.into(),
            duration_sec: Some(secs),
            file_size: Some(size),
            ..Track::new(path)
        })
        .unwrap()
    }

    #[test]
    fn finds_groups() {
        let lib = Library::open_in_memory().unwrap();
        let a = add(&lib, "/a/Song.mp3", "DJ X", "Song", 300.0, 1000);
        let b = add(&lib, "/b/dj x - song.flac", "dj x", "Song!", 301.5, 5000);
        let c = add(&lib, "/c/Song.mp3", "", "", 300.0, 1000); // same file, no tags
        let _edit = add(&lib, "/a/Song Edit.mp3", "DJ X", "Song", 210.0, 800); // radio edit
        let _other = add(&lib, "/a/Other.mp3", "DJ X", "Other", 300.0, 900);
        lib.set_cues(b, &[Cue::hot_cue(0, 1.0)]).unwrap();

        let groups = find(&lib).unwrap();
        assert_eq!(groups.len(), 1);
        // b has cues, so it is proposed for keeping; a and c are joined via the same file.
        assert_eq!(groups[0].tracks, [b, a, c]);
        assert_eq!(groups[0].reason, DuplicateReason::SameTags);
    }

    #[test]
    fn merge_moves_everything_to_the_kept_track() {
        let lib = Library::open_in_memory().unwrap();
        let keep = add(&lib, "/a/Song.flac", "DJ X", "Song", 300.0, 9000);
        let dup = add(&lib, "/b/Song.mp3", "DJ X", "Song", 300.2, 3000);
        let mut d = lib.track(dup).unwrap().unwrap();
        d.genre = "Techno".into();
        d.rating = 4;
        lib.update_track(&d).unwrap();
        lib.set_cues(dup, &[Cue::hot_cue(0, 12.0), Cue::hot_cue(1, 60.0)])
            .unwrap();
        lib.set_beat_markers(dup, &[BeatMarker::new(0.1, 128.0)])
            .unwrap();
        lib.set_track_source(dup, "rekordbox", "42").unwrap();
        let crate_ = lib.create_node(None, "Crate", NodeKind::Crate).unwrap();
        lib.set_node_tracks(crate_, &[keep, dup]).unwrap();
        let list = lib.create_node(None, "Set", NodeKind::Playlist).unwrap();
        lib.set_node_tracks(list, &[dup, keep, dup]).unwrap();

        let removed = merge(
            &lib,
            &[Merge {
                keep,
                remove: vec![dup],
            }],
        )
        .unwrap();
        assert_eq!(removed, 1);
        assert!(lib.track(dup).unwrap().is_none());
        let k = lib.track(keep).unwrap().unwrap();
        assert_eq!(k.genre, "Techno");
        assert_eq!(k.rating, 4);
        assert_eq!(lib.cues(keep).unwrap().len(), 2);
        assert_eq!(lib.beat_markers(keep).unwrap().len(), 1);
        assert_eq!(lib.node_tracks(crate_).unwrap(), [keep]);
        assert_eq!(lib.node_tracks(list).unwrap(), [keep, keep, keep]);
        assert_eq!(
            lib.track_id_by_source("rekordbox", "42").unwrap(),
            Some(keep)
        );
        assert!(find(&lib).unwrap().is_empty());
    }
}

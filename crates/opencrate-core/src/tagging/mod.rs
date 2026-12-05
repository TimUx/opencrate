// SPDX-License-Identifier: GPL-3.0-or-later
//! Completing missing tags from MusicBrainz, optionally after recognising the audio with AcoustID.
//!
//! [`lookup`] only reads: it returns candidates per track, each with the fields it would fill by
//! default (empty fields and titles that were only guessed from the file name). [`apply`] stores
//! the fields the user accepted in the library – never in the audio files – and remembers the
//! MusicBrainz recording id as a track source, so a later lookup goes straight to it.

pub mod fingerprint;
pub mod musicbrainz;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::db::Library;
use crate::model::{Track, TrackId};
use crate::{Error, Result};

pub use musicbrainz::Client;

/// Source name of MusicBrainz recording ids in the track sources.
pub const SOURCE: &str = "musicbrainz";
/// AcoustID matches below this score are ignored.
const MIN_FINGERPRINT_SCORE: f64 = 0.5;
/// Search results below this score are ignored.
const MIN_SEARCH_SCORE: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    /// The track already had a MusicBrainz id.
    Known,
    /// Recognised by its sound (AcoustID).
    Fingerprint,
    /// Found by artist and title.
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagField {
    Title,
    Artist,
    Album,
    Genre,
    Year,
    TrackNo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub recording_id: String,
    pub release_id: Option<String>,
    pub release_group_id: Option<String>,
    /// Album, year and track number come from a compilation or DJ mix (no original release known).
    pub compilation: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: Option<i32>,
    pub track_no: Option<u32>,
    pub genre: String,
    pub duration_sec: Option<f64>,
    /// 0…1
    pub score: f64,
    pub via: MatchKind,
    /// Fields to take over by default (see [`default_fields`]).
    pub fill: Vec<TagField>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrackMatches {
    pub track_id: TrackId,
    /// Best first.
    pub candidates: Vec<Candidate>,
    /// Why nothing could be looked up (unreadable file, network error, …).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LookupProgress {
    pub done: usize,
    pub total: usize,
    pub track_id: TrackId,
    pub path: String,
}

#[derive(Debug, Clone, Default)]
pub struct LookupOptions {
    /// AcoustID application key; without it only tracks with artist/title can be found.
    pub acoustid_key: Option<String>,
    /// Use the fingerprint even when artist and title are known (slower, but finds the exact
    /// recording).
    pub always_fingerprint: bool,
    /// Candidates per track (at least 1).
    pub max_candidates: usize,
}

/// The AcoustID key: `OPENCRATE_ACOUSTID_KEY` at run time, else the one built in (release builds
/// get it from the CI secret of the same name), else none.
pub fn default_acoustid_key() -> Option<String> {
    std::env::var("OPENCRATE_ACOUSTID_KEY")
        .ok()
        .or_else(|| option_env!("OPENCRATE_ACOUSTID_KEY").map(str::to_string))
        .filter(|k| !k.trim().is_empty())
}

/// Looks up `ids` one after another (the services allow ~1 request per second).
pub fn lookup(
    lib: &Library,
    ids: &[TrackId],
    opts: &LookupOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(LookupProgress),
) -> Result<Vec<TrackMatches>> {
    let mut client = Client::new(opts.acoustid_key.clone());
    let mut out = Vec::with_capacity(ids.len());
    for (i, &id) in ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some(track) = lib.track(id)? else {
            continue;
        };
        progress(LookupProgress {
            done: i,
            total: ids.len(),
            track_id: id,
            path: track.path.clone(),
        });
        let known = lib
            .track_sources(id)?
            .into_iter()
            .find(|s| s.app == SOURCE)
            .map(|s| s.external_id);
        let (mut candidates, error) = match lookup_one(&mut client, &track, known.as_deref(), opts)
        {
            Ok(c) => (c, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        for c in &mut candidates {
            c.fill = default_fields(&track, c);
        }
        out.push(TrackMatches {
            track_id: id,
            candidates,
            error,
        });
    }
    progress(LookupProgress {
        done: out.len(),
        total: ids.len(),
        track_id: 0,
        path: String::new(),
    });
    Ok(out)
}

fn lookup_one(
    client: &mut Client,
    track: &Track,
    known: Option<&str>,
    opts: &LookupOptions,
) -> Result<Vec<Candidate>> {
    let max = opts.max_candidates.max(1);
    if let Some(id) = known
        && let Some(c) = client.recording(id)?
    {
        return Ok(vec![c]);
    }

    let has_names = !track.title.trim().is_empty() && !title_from_file_name(track);
    let file = Path::new(&track.path);
    let mut out: Vec<Candidate> = Vec::new();

    if client.has_acoustid() && (opts.always_fingerprint || !has_names) && file.is_file() {
        let fp = fingerprint::fingerprint(file)?;
        for (id, score) in client.acoustid(&fp)? {
            if score < MIN_FINGERPRINT_SCORE || out.len() >= max {
                break;
            }
            if let Some(c) = client.recording(&id)? {
                out.push(Candidate {
                    score,
                    via: MatchKind::Fingerprint,
                    ..c
                });
            }
        }
    }

    if out.is_empty() && !track.title.trim().is_empty() {
        let artist = if track.artist.trim().is_empty() {
            ""
        } else {
            &track.artist
        };
        let mut found = client.search(artist, &track.title)?;
        for c in &mut found {
            // Very different lengths are probably another version (radio edit, remix).
            if let (Some(a), Some(b)) = (track.duration_sec, c.duration_sec)
                && (a - b).abs() > 15.0
            {
                c.score *= 0.7;
            }
        }
        found.retain(|c| c.score >= MIN_SEARCH_SCORE);
        found.sort_by(|a, b| {
            rank(b)
                .partial_cmp(&rank(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // The same title/artist/album from several recordings is one choice for the user.
        let mut seen = Vec::new();
        found.retain(|c| {
            let k = (
                c.title.to_lowercase(),
                c.artist.to_lowercase(),
                c.album.to_lowercase(),
            );
            let new = !seen.contains(&k);
            seen.push(k);
            new
        });
        found.truncate(max);
        out = found;
    }
    // Genres hang on the release group; one extra request for the best candidate only.
    if let Some(best) = out.first_mut()
        && best.genre.is_empty()
        && let Some(group) = best.release_group_id.clone()
    {
        best.genre = client.release_group_genre(&group)?;
    }
    if out.is_empty() && !client.has_acoustid() && !has_names {
        return Err(Error::Invalid(
            "no artist/title to search for – an AcoustID key is needed to recognise the audio"
                .into(),
        ));
    }
    Ok(out)
}

/// Sort key for search results: score in steps of 5 %, then candidates with an album, then the
/// artist's own releases before compilations, then the oldest release.
fn rank(c: &Candidate) -> (i64, bool, bool, i32) {
    (
        (c.score * 20.0).round() as i64,
        !c.album.is_empty(),
        !c.compilation,
        -c.year.unwrap_or(9999),
    )
}

/// True when the title was only guessed from the file name during import.
fn title_from_file_name(track: &Track) -> bool {
    let stem = Path::new(track.file_name())
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = stem.trim();
    track.title == stem
        || stem
            .split_once(" - ")
            .is_some_and(|(a, t)| a.trim() == track.artist && t.trim() == track.title)
}

/// Fields to take over without asking: empty ones, plus title and artist when they were only
/// guessed from the file name and the match comes from the fingerprint or a known id.
pub fn default_fields(track: &Track, c: &Candidate) -> Vec<TagField> {
    let guessed = title_from_file_name(track) && c.via != MatchKind::Search;
    let mut f = Vec::new();
    let mut take = |field, current_empty: bool, new_empty: bool, differs: bool| {
        if !new_empty && differs && (current_empty || (guessed && field_is_name(field))) {
            f.push(field);
        }
    };
    take(
        TagField::Title,
        track.title.trim().is_empty(),
        c.title.is_empty(),
        track.title != c.title,
    );
    take(
        TagField::Artist,
        track.artist.trim().is_empty(),
        c.artist.is_empty(),
        track.artist != c.artist,
    );
    take(
        TagField::Album,
        track.album.trim().is_empty(),
        c.album.is_empty(),
        track.album != c.album,
    );
    take(
        TagField::Genre,
        track.genre.trim().is_empty(),
        c.genre.is_empty(),
        track.genre != c.genre,
    );
    take(
        TagField::Year,
        track.year.is_none(),
        c.year.is_none(),
        track.year != c.year,
    );
    take(
        TagField::TrackNo,
        track.track_no.is_none(),
        c.track_no.is_none(),
        track.track_no != c.track_no,
    );
    f
}

fn field_is_name(f: TagField) -> bool {
    matches!(f, TagField::Title | TagField::Artist)
}

/// Accepted values for one track; `None` leaves a field unchanged.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TagUpdate {
    pub track_id: TrackId,
    pub recording_id: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track_no: Option<u32>,
}

impl TagUpdate {
    /// The candidate's values for `fields`.
    pub fn from_candidate(track_id: TrackId, c: &Candidate, fields: &[TagField]) -> Self {
        let has = |f| fields.contains(&f);
        Self {
            track_id,
            recording_id: Some(c.recording_id.clone()),
            title: has(TagField::Title).then(|| c.title.clone()),
            artist: has(TagField::Artist).then(|| c.artist.clone()),
            album: has(TagField::Album).then(|| c.album.clone()),
            genre: has(TagField::Genre).then(|| c.genre.clone()),
            year: if has(TagField::Year) { c.year } else { None },
            track_no: if has(TagField::TrackNo) {
                c.track_no
            } else {
                None
            },
        }
    }
}

/// Stores the accepted values (atomically). Returns the number of changed tracks.
pub fn apply(lib: &Library, updates: &[TagUpdate]) -> Result<usize> {
    lib.transaction(|lib| {
        let mut changed = 0;
        for u in updates {
            let Some(mut t) = lib.track(u.track_id)? else {
                continue;
            };
            let before = t.clone();
            let set = |dst: &mut String, v: &Option<String>| {
                if let Some(v) = v.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    *dst = v.to_string();
                }
            };
            set(&mut t.title, &u.title);
            set(&mut t.artist, &u.artist);
            set(&mut t.album, &u.album);
            set(&mut t.genre, &u.genre);
            if u.year.is_some() {
                t.year = u.year;
            }
            if u.track_no.is_some() {
                t.track_no = u.track_no;
            }
            if t != before {
                lib.update_track(&t)?;
                changed += 1;
            }
            // Keep the id for later lookups – unless another track (a duplicate file) has it.
            if let Some(rec) = u.recording_id.as_deref().filter(|r| !r.is_empty())
                && lib
                    .track_id_by_source(SOURCE, rec)?
                    .is_none_or(|owner| owner == t.id)
            {
                lib.set_track_source(t.id, SOURCE, rec)?;
            }
        }
        Ok(changed)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(via: MatchKind) -> Candidate {
        Candidate {
            recording_id: "rec".into(),
            release_id: None,
            release_group_id: None,
            compilation: false,
            title: "Strings of Life".into(),
            artist: "Rhythim Is Rhythim".into(),
            album: "Strings of Life".into(),
            year: Some(1987),
            track_no: Some(1),
            genre: "Detroit Techno".into(),
            duration_sec: Some(397.0),
            score: 0.9,
            via,
            fill: Vec::new(),
        }
    }

    #[test]
    fn default_fields_fill_gaps_and_guessed_names() {
        // Title guessed from "track01.mp3": the fingerprint match replaces it.
        let mut t = Track::new("/m/track01.mp3");
        t.title = "track01".into();
        t.genre = "Techno".into();
        use TagField::*;
        assert_eq!(
            default_fields(&t, &candidate(MatchKind::Fingerprint)),
            [Title, Artist, Album, Year, TrackNo]
        );
        // A search hit never overwrites a name, even a guessed one.
        assert_eq!(
            default_fields(&t, &candidate(MatchKind::Search)),
            [Artist, Album, Year, TrackNo]
        );
        // Real tags stay.
        let mut t = Track::new("/m/x.mp3");
        t.title = "Strings Of Life (Remix)".into();
        t.artist = "Derrick May".into();
        t.year = Some(1987);
        assert_eq!(
            default_fields(&t, &candidate(MatchKind::Fingerprint)),
            [Album, Genre, TrackNo]
        );
    }

    #[test]
    fn apply_changes_only_accepted_fields_and_keeps_ids_unique() {
        let lib = Library::open_in_memory().unwrap();
        let a = lib.insert_track(&Track::new("/m/a.mp3")).unwrap();
        let mut tb = Track::new("/m/b.flac");
        tb.album = "Mine".into();
        let b = lib.insert_track(&tb).unwrap();
        let c = candidate(MatchKind::Fingerprint);

        let n = apply(
            &lib,
            &[
                TagUpdate::from_candidate(a, &c, &[TagField::Title, TagField::Year]),
                TagUpdate::from_candidate(b, &c, &[TagField::Genre]),
            ],
        )
        .unwrap();
        assert_eq!(n, 2);
        let ta = lib.track(a).unwrap().unwrap();
        assert_eq!(
            (ta.title.as_str(), ta.year, ta.album.as_str()),
            ("Strings of Life", Some(1987), "")
        );
        let tb = lib.track(b).unwrap().unwrap();
        assert_eq!(
            (tb.genre.as_str(), tb.album.as_str()),
            ("Detroit Techno", "Mine")
        );
        // The recording id belongs to the first track; the duplicate does not steal it.
        assert_eq!(lib.track_id_by_source(SOURCE, "rec").unwrap(), Some(a));
        assert!(lib.track_sources(b).unwrap().is_empty());
        // Nothing to change: nothing counted.
        assert_eq!(
            apply(
                &lib,
                &[TagUpdate::from_candidate(a, &c, &[TagField::Title])]
            )
            .unwrap(),
            0
        );
    }
}

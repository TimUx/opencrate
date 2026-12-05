// SPDX-License-Identifier: GPL-3.0-or-later
//! Tracks, cues, beatgrids, waveforms and track sources.

use rusqlite::{OptionalExtension, Row, params};

use super::{Library, now};
use crate::key::Key;
use crate::model::{
    BeatMarker, Cue, CueId, CueKind, HOT_CUE_SLOTS, LibraryStats, Track, TrackChange, TrackId,
    TrackSource, Waveform,
};
use crate::{Error, Result};

const TRACK_COLUMNS: &str = "id, path, title, artist, album, genre, comment, year, track_no, \
     duration_sec, bitrate, samplerate, file_size, file_mtime, bpm, bpm_locked, key, rating, \
     color, date_added, analyzed_at, missing, energy";

fn track_from_row(r: &Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: r.get(0)?,
        path: r.get(1)?,
        title: r.get(2)?,
        artist: r.get(3)?,
        album: r.get(4)?,
        genre: r.get(5)?,
        comment: r.get(6)?,
        year: r.get(7)?,
        track_no: r.get(8)?,
        duration_sec: r.get(9)?,
        bitrate: r.get(10)?,
        samplerate: r.get(11)?,
        file_size: r.get(12)?,
        file_mtime: r.get(13)?,
        bpm: r.get(14)?,
        bpm_locked: r.get(15)?,
        key: r.get::<_, Option<u8>>(16)?.and_then(Key::new),
        rating: r.get(17)?,
        color: r.get(18)?,
        date_added: r.get(19)?,
        analyzed_at: r.get(20)?,
        missing: r.get(21)?,
        energy: r.get(22)?,
    })
}

fn cue_from_row(r: &Row<'_>) -> rusqlite::Result<Cue> {
    let kind: String = r.get(2)?;
    Ok(Cue {
        id: r.get(0)?,
        track_id: r.get(1)?,
        kind: CueKind::parse(&kind).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                2,
                rusqlite::types::Type::Text,
                format!("unknown cue kind {kind}").into(),
            )
        })?,
        slot: r.get(3)?,
        start_sec: r.get(4)?,
        length_sec: r.get(5)?,
        label: r.get(6)?,
        color: r.get(7)?,
    })
}

fn validate_track(t: &Track) -> Result<()> {
    if t.path.is_empty() {
        return Err(Error::Invalid("track path is empty".into()));
    }
    if t.rating > 5 {
        return Err(Error::Invalid(format!(
            "rating {} out of range 0..=5",
            t.rating
        )));
    }
    if t.energy.is_some_and(|e| !(1..=10).contains(&e)) {
        return Err(Error::Invalid(format!(
            "energy {:?} out of range 1..=10",
            t.energy
        )));
    }
    if t.bpm.is_some_and(|b| !(b.is_finite() && b > 0.0)) {
        return Err(Error::Invalid(format!("invalid BPM {:?}", t.bpm)));
    }
    Ok(())
}

fn validate_cue(c: &Cue) -> Result<()> {
    if !c.start_sec.is_finite() || !c.length_sec.is_finite() || c.length_sec < 0.0 {
        return Err(Error::Invalid(format!(
            "invalid cue position {} / length {}",
            c.start_sec, c.length_sec
        )));
    }
    if c.slot.is_some_and(|s| s >= HOT_CUE_SLOTS) {
        return Err(Error::Invalid(format!(
            "hot cue slot {:?} out of range",
            c.slot
        )));
    }
    if c.kind == CueKind::HotCue && c.slot.is_none() {
        return Err(Error::Invalid("hot cue without slot".into()));
    }
    Ok(())
}

impl Library {
    // ---- tracks -------------------------------------------------------------------------------

    /// Stores a new track and returns its id. `track.id` is ignored; `date_added = 0` means now.
    pub fn insert_track(&self, track: &Track) -> Result<TrackId> {
        validate_track(track)?;
        let date_added = if track.date_added == 0 {
            now()
        } else {
            track.date_added
        };
        self.conn.execute(
            "INSERT INTO tracks (path, title, artist, album, genre, comment, year, track_no,
                 duration_sec, bitrate, samplerate, file_size, file_mtime, bpm, bpm_locked, key,
                 rating, color, date_added, analyzed_at, missing, energy)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19, ?20, ?21, ?22)",
            params![
                track.path,
                track.title,
                track.artist,
                track.album,
                track.genre,
                track.comment,
                track.year,
                track.track_no,
                track.duration_sec,
                track.bitrate,
                track.samplerate,
                track.file_size,
                track.file_mtime,
                track.bpm,
                track.bpm_locked,
                track.key.map(Key::value),
                track.rating,
                track.color,
                date_added,
                track.analyzed_at,
                track.missing,
                track.energy,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Overwrites all fields of the track with id `track.id`.
    pub fn update_track(&self, track: &Track) -> Result<()> {
        validate_track(track)?;
        let n = self.conn.execute(
            "UPDATE tracks SET path = ?2, title = ?3, artist = ?4, album = ?5, genre = ?6,
                 comment = ?7, year = ?8, track_no = ?9, duration_sec = ?10, bitrate = ?11,
                 samplerate = ?12, file_size = ?13, file_mtime = ?14, bpm = ?15, bpm_locked = ?16,
                 key = ?17, rating = ?18, color = ?19, date_added = ?20, analyzed_at = ?21,
                 missing = ?22, energy = ?23
             WHERE id = ?1",
            params![
                track.id,
                track.path,
                track.title,
                track.artist,
                track.album,
                track.genre,
                track.comment,
                track.year,
                track.track_no,
                track.duration_sec,
                track.bitrate,
                track.samplerate,
                track.file_size,
                track.file_mtime,
                track.bpm,
                track.bpm_locked,
                track.key.map(Key::value),
                track.rating,
                track.color,
                track.date_added,
                track.analyzed_at,
                track.missing,
                track.energy,
            ],
        )?;
        if n == 0 {
            return Err(Error::NotFound("track", track.id));
        }
        Ok(())
    }

    /// Sets the same fields on several tracks (atomically); returns the changed tracks.
    pub fn change_tracks(&self, ids: &[TrackId], changes: &[TrackChange]) -> Result<Vec<Track>> {
        self.transaction(|lib| {
            let mut out = Vec::with_capacity(ids.len());
            for &id in ids {
                let mut t = lib.track(id)?.ok_or(Error::NotFound("track", id))?;
                for c in changes {
                    c.apply(&mut t);
                }
                lib.update_track(&t)?;
                out.push(t);
            }
            Ok(out)
        })
    }

    pub fn track(&self, id: TrackId) -> Result<Option<Track>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {TRACK_COLUMNS} FROM tracks WHERE id = ?1"),
                [id],
                track_from_row,
            )
            .optional()?)
    }

    pub fn track_by_path(&self, path: &str) -> Result<Option<Track>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {TRACK_COLUMNS} FROM tracks WHERE path = ?1"),
                [path],
                track_from_row,
            )
            .optional()?)
    }

    /// All tracks, sorted by artist and title.
    pub fn tracks(&self) -> Result<Vec<Track>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {TRACK_COLUMNS} FROM tracks ORDER BY artist COLLATE NOCASE, title COLLATE NOCASE"
        ))?;
        let rows = stmt.query_map([], track_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Tracks whose title, artist, album, genre or file path contain every word of `query`
    /// (case-insensitive for ASCII).
    pub fn search_tracks(&self, query: &str) -> Result<Vec<Track>> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| {
                let escaped = w
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_");
                format!("%{escaped}%")
            })
            .collect();
        if words.is_empty() {
            return self.tracks();
        }
        let cond = (1..=words.len())
            .map(|i| {
                format!(
                    "(title LIKE ?{i} ESCAPE '\\' OR artist LIKE ?{i} ESCAPE '\\' \
                     OR album LIKE ?{i} ESCAPE '\\' OR genre LIKE ?{i} ESCAPE '\\' \
                     OR path LIKE ?{i} ESCAPE '\\')"
                )
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TRACK_COLUMNS} FROM tracks WHERE {cond}
             ORDER BY artist COLLATE NOCASE, title COLLATE NOCASE"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(words.iter()), track_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Deletes the track together with its cues, beatgrid, waveform and playlist entries.
    pub fn delete_track(&self, id: TrackId) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM tracks WHERE id = ?1", [id])?
            == 0
        {
            return Err(Error::NotFound("track", id));
        }
        Ok(())
    }

    pub fn set_track_missing(&self, id: TrackId, missing: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET missing = ?2 WHERE id = ?1",
            params![id, missing],
        )?;
        Ok(())
    }

    // ---- cues ---------------------------------------------------------------------------------

    /// Cues of a track, sorted by position.
    pub fn cues(&self, track_id: TrackId) -> Result<Vec<Cue>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, track_id, kind, slot, start_sec, length_sec, label, color
             FROM cues WHERE track_id = ?1 ORDER BY start_sec, id",
        )?;
        let rows = stmt.query_map([track_id], cue_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a cue to `cue.track_id`. Fails if its slot is already taken.
    pub fn add_cue(&self, cue: &Cue) -> Result<CueId> {
        validate_cue(cue)?;
        self.conn.execute(
            "INSERT INTO cues (track_id, kind, slot, start_sec, length_sec, label, color)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                cue.track_id,
                cue.kind.as_str(),
                cue.slot,
                cue.start_sec,
                cue.length_sec,
                cue.label,
                cue.color
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_cue(&self, cue: &Cue) -> Result<()> {
        validate_cue(cue)?;
        let n = self.conn.execute(
            "UPDATE cues SET kind = ?2, slot = ?3, start_sec = ?4, length_sec = ?5, label = ?6,
                 color = ?7 WHERE id = ?1",
            params![
                cue.id,
                cue.kind.as_str(),
                cue.slot,
                cue.start_sec,
                cue.length_sec,
                cue.label,
                cue.color
            ],
        )?;
        if n == 0 {
            return Err(Error::NotFound("cue", cue.id));
        }
        Ok(())
    }

    pub fn delete_cue(&self, id: CueId) -> Result<()> {
        if self.conn.execute("DELETE FROM cues WHERE id = ?1", [id])? == 0 {
            return Err(Error::NotFound("cue", id));
        }
        Ok(())
    }

    /// Replaces all cues of a track (the `track_id` and `id` of the given cues are ignored).
    pub fn set_cues(&self, track_id: TrackId, cues: &[Cue]) -> Result<()> {
        self.transaction(|lib| {
            lib.conn
                .execute("DELETE FROM cues WHERE track_id = ?1", [track_id])?;
            for cue in cues {
                lib.add_cue(&Cue {
                    track_id,
                    ..cue.clone()
                })?;
            }
            Ok(())
        })
    }

    // ---- beatgrid -----------------------------------------------------------------------------

    pub fn beat_markers(&self, track_id: TrackId) -> Result<Vec<BeatMarker>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT position_sec, bpm, beat_in_bar FROM beat_markers
             WHERE track_id = ?1 ORDER BY position_sec",
        )?;
        let rows = stmt.query_map([track_id], |r| {
            Ok(BeatMarker {
                position_sec: r.get(0)?,
                bpm: r.get(1)?,
                beat_in_bar: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the beatgrid of a track. An empty slice removes it.
    pub fn set_beat_markers(&self, track_id: TrackId, markers: &[BeatMarker]) -> Result<()> {
        for m in markers {
            if !(m.position_sec.is_finite() && m.bpm.is_finite() && m.bpm > 0.0)
                || !(1..=4).contains(&m.beat_in_bar)
            {
                return Err(Error::Invalid(format!("invalid beat marker {m:?}")));
            }
        }
        self.transaction(|lib| {
            lib.conn
                .execute("DELETE FROM beat_markers WHERE track_id = ?1", [track_id])?;
            let mut stmt = lib.conn.prepare_cached(
                "INSERT INTO beat_markers (track_id, position_sec, bpm, beat_in_bar)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            for m in markers {
                stmt.execute(params![track_id, m.position_sec, m.bpm, m.beat_in_bar])?;
            }
            Ok(())
        })
    }

    // ---- waveform -----------------------------------------------------------------------------

    pub fn waveform(&self, track_id: TrackId) -> Result<Option<Waveform>> {
        Ok(self
            .conn
            .query_row(
                "SELECT version, overview, detail FROM waveforms WHERE track_id = ?1",
                [track_id],
                |r| {
                    Ok(Waveform {
                        version: r.get(0)?,
                        overview: r.get(1)?,
                        detail: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn set_waveform(&self, track_id: TrackId, waveform: &Waveform) -> Result<()> {
        self.conn.execute(
            "INSERT INTO waveforms (track_id, version, overview, detail) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (track_id) DO UPDATE SET
                 version = excluded.version, overview = excluded.overview, detail = excluded.detail",
            params![track_id, waveform.version, waveform.overview, waveform.detail],
        )?;
        Ok(())
    }

    // ---- sources ------------------------------------------------------------------------------

    /// Records that `track_id` corresponds to `external_id` in `app` (replaces an older mapping).
    pub fn set_track_source(&self, track_id: TrackId, app: &str, external_id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO track_sources (track_id, app, external_id, imported_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (app, external_id) DO UPDATE SET
                 track_id = excluded.track_id, imported_at = excluded.imported_at",
            params![track_id, app, external_id, now()],
        )?;
        Ok(())
    }

    pub fn track_id_by_source(&self, app: &str, external_id: &str) -> Result<Option<TrackId>> {
        Ok(self
            .conn
            .query_row(
                "SELECT track_id FROM track_sources WHERE app = ?1 AND external_id = ?2",
                [app, external_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn track_sources(&self, track_id: TrackId) -> Result<Vec<TrackSource>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT app, external_id, imported_at FROM track_sources
             WHERE track_id = ?1 ORDER BY app, external_id",
        )?;
        let rows = stmt.query_map([track_id], |r| {
            Ok(TrackSource {
                app: r.get(0)?,
                external_id: r.get(1)?,
                imported_at: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- statistics ---------------------------------------------------------------------------

    pub fn stats(&self) -> Result<LibraryStats> {
        Ok(self.conn.query_row(
            "SELECT
                (SELECT count(*) FROM tracks),
                (SELECT count(*) FROM tracks WHERE missing),
                (SELECT count(*) FROM tracks WHERE analyzed_at IS NOT NULL),
                (SELECT count(*) FROM cues WHERE slot IS NOT NULL),
                (SELECT count(*) FROM cues),
                (SELECT count(*) FROM nodes WHERE kind = 'playlist'),
                (SELECT count(*) FROM nodes WHERE kind = 'crate'),
                (SELECT count(*) FROM nodes WHERE kind = 'folder')",
            [],
            |r| {
                Ok(LibraryStats {
                    tracks: r.get(0)?,
                    missing: r.get(1)?,
                    analyzed: r.get(2)?,
                    hot_cues: r.get(3)?,
                    cues: r.get(4)?,
                    playlists: r.get(5)?,
                    crates: r.get(6)?,
                    folders: r.get(7)?,
                })
            },
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track(path: &str) -> Track {
        Track {
            title: "Strings of Life".into(),
            artist: "Rhythim Is Rhythim".into(),
            album: "Strings of Life".into(),
            genre: "Detroit Techno".into(),
            year: Some(1987),
            track_no: Some(1),
            duration_sec: Some(372.5),
            bitrate: Some(320),
            samplerate: Some(44100),
            file_size: Some(14_900_000),
            file_mtime: Some(1_700_000_000),
            bpm: Some(126.0),
            key: Key::new(21),
            rating: 5,
            color: Some(0xff7a1a),
            date_added: 1_600_000_000,
            ..Track::new(path)
        }
    }

    #[test]
    fn track_roundtrip() {
        let lib = Library::open_in_memory().unwrap();
        let mut t = sample_track("/music/strings.mp3");
        let id = lib.insert_track(&t).unwrap();
        t.id = id;
        assert_eq!(lib.track(id).unwrap().unwrap(), t);
        assert_eq!(lib.track_by_path("/music/strings.mp3").unwrap().unwrap(), t);

        t.bpm = Some(125.98);
        t.bpm_locked = true;
        t.key = None;
        t.missing = true;
        lib.update_track(&t).unwrap();
        assert_eq!(lib.track(id).unwrap().unwrap(), t);
    }

    #[test]
    fn date_added_defaults_to_now() {
        let lib = Library::open_in_memory().unwrap();
        let id = lib.insert_track(&Track::new("/x.mp3")).unwrap();
        assert!(lib.track(id).unwrap().unwrap().date_added > 1_700_000_000);
    }

    #[test]
    fn rejects_invalid_tracks_and_duplicate_paths() {
        let lib = Library::open_in_memory().unwrap();
        assert!(lib.insert_track(&Track::new("")).is_err());
        assert!(
            lib.insert_track(&Track {
                rating: 6,
                ..Track::new("/a")
            })
            .is_err()
        );
        assert!(
            lib.insert_track(&Track {
                bpm: Some(f64::NAN),
                ..Track::new("/a")
            })
            .is_err()
        );
        lib.insert_track(&Track::new("/a")).unwrap();
        assert!(lib.insert_track(&Track::new("/a")).is_err());
        assert!(matches!(
            lib.update_track(&Track {
                id: 999,
                ..Track::new("/b")
            }),
            Err(Error::NotFound("track", 999))
        ));
    }

    #[test]
    fn search_matches_all_words_and_escapes_wildcards() {
        let lib = Library::open_in_memory().unwrap();
        lib.insert_track(&sample_track("/music/strings.mp3"))
            .unwrap();
        lib.insert_track(&Track {
            title: "100% Pure".into(),
            artist: "Someone".into(),
            ..Track::new("/music/pure.mp3")
        })
        .unwrap();
        assert_eq!(lib.search_tracks("rhythim strings").unwrap().len(), 1);
        assert_eq!(lib.search_tracks("detroit").unwrap().len(), 1);
        assert_eq!(lib.search_tracks("100%").unwrap().len(), 1);
        assert_eq!(lib.search_tracks("0%P").unwrap().len(), 0);
        assert_eq!(lib.search_tracks("  ").unwrap().len(), 2);
        assert_eq!(lib.search_tracks("music").unwrap().len(), 2);
    }

    #[test]
    fn cues_roundtrip_sorted_and_slot_unique() {
        let lib = Library::open_in_memory().unwrap();
        let tid = lib.insert_track(&Track::new("/a.mp3")).unwrap();
        let cues = vec![
            Cue::hot_cue(1, 64.123)
                .with_label("Drop")
                .with_color(0xff0000),
            Cue::hot_cue(0, 0.5),
            Cue::memory(30.0),
            Cue::looped(Some(2), 96.0, 7.5),
            Cue {
                kind: CueKind::Load,
                slot: None,
                ..Cue::hot_cue(0, 0.25)
            },
        ];
        lib.set_cues(tid, &cues).unwrap();
        let stored = lib.cues(tid).unwrap();
        let starts: Vec<f64> = stored.iter().map(|c| c.start_sec).collect();
        assert_eq!(starts, [0.25, 0.5, 30.0, 64.123, 96.0]);
        assert!(stored.iter().all(|c| c.track_id == tid));
        assert_eq!(stored[3].label, "Drop");
        assert_eq!(stored[3].color, Some(0xff0000));
        assert_eq!(stored[4].length_sec, 7.5);

        // Slot 1 is taken.
        assert!(
            lib.add_cue(&Cue {
                track_id: tid,
                ..Cue::hot_cue(1, 10.0)
            })
            .is_err()
        );
        // Invalid cues are rejected before touching the DB.
        assert!(lib.add_cue(&Cue::hot_cue(8, 1.0)).is_err());
        assert!(
            lib.add_cue(&Cue {
                slot: None,
                ..Cue::hot_cue(0, 1.0)
            })
            .is_err()
        );

        let mut moved = stored[1].clone();
        moved.start_sec = 1.0;
        lib.update_cue(&moved).unwrap();
        lib.delete_cue(stored[2].id).unwrap();
        assert_eq!(lib.cues(tid).unwrap().len(), 4);

        // Replacing keeps nothing of the old set.
        lib.set_cues(tid, &[Cue::memory(5.0)]).unwrap();
        assert_eq!(lib.cues(tid).unwrap().len(), 1);
    }

    #[test]
    fn set_cues_is_atomic() {
        let lib = Library::open_in_memory().unwrap();
        let tid = lib.insert_track(&Track::new("/a.mp3")).unwrap();
        lib.set_cues(tid, &[Cue::memory(1.0)]).unwrap();
        // Two cues on the same slot -> the whole replacement fails and the old cue survives.
        let res = lib.set_cues(tid, &[Cue::hot_cue(0, 1.0), Cue::hot_cue(0, 2.0)]);
        assert!(res.is_err());
        assert_eq!(
            lib.cues(tid).unwrap(),
            vec![Cue {
                id: lib.cues(tid).unwrap()[0].id,
                track_id: tid,
                ..Cue::memory(1.0)
            }]
        );
    }

    #[test]
    fn beatgrid_and_waveform() {
        let lib = Library::open_in_memory().unwrap();
        let tid = lib.insert_track(&Track::new("/a.mp3")).unwrap();
        let grid = vec![
            BeatMarker::new(0.12, 128.0),
            BeatMarker {
                position_sec: 60.12,
                bpm: 130.0,
                beat_in_bar: 3,
            },
        ];
        lib.set_beat_markers(tid, &grid).unwrap();
        assert_eq!(lib.beat_markers(tid).unwrap(), grid);
        assert!(
            lib.set_beat_markers(tid, &[BeatMarker::new(0.0, 0.0)])
                .is_err()
        );
        lib.set_beat_markers(tid, &[]).unwrap();
        assert!(lib.beat_markers(tid).unwrap().is_empty());

        assert!(lib.waveform(tid).unwrap().is_none());
        let wf = Waveform {
            version: 1,
            overview: vec![1, 2, 3],
            detail: vec![4; 1000],
        };
        lib.set_waveform(tid, &wf).unwrap();
        lib.set_waveform(tid, &wf).unwrap();
        assert_eq!(lib.waveform(tid).unwrap().unwrap(), wf);
    }

    #[test]
    fn deleting_a_track_cascades() {
        let lib = Library::open_in_memory().unwrap();
        let tid = lib.insert_track(&Track::new("/a.mp3")).unwrap();
        lib.set_cues(tid, &[Cue::hot_cue(0, 1.0)]).unwrap();
        lib.set_beat_markers(tid, &[BeatMarker::new(0.0, 120.0)])
            .unwrap();
        lib.set_track_source(tid, "mixxx", "42").unwrap();
        lib.delete_track(tid).unwrap();
        assert!(lib.cues(tid).unwrap().is_empty());
        assert!(lib.beat_markers(tid).unwrap().is_empty());
        assert_eq!(lib.track_id_by_source("mixxx", "42").unwrap(), None);
        assert!(lib.delete_track(tid).is_err());
    }

    #[test]
    fn sources_map_external_ids() {
        let lib = Library::open_in_memory().unwrap();
        let a = lib.insert_track(&Track::new("/a.mp3")).unwrap();
        let b = lib.insert_track(&Track::new("/b.mp3")).unwrap();
        lib.set_track_source(a, "mixxx", "7").unwrap();
        lib.set_track_source(a, "traktor", "E:/:Music/:a.mp3")
            .unwrap();
        assert_eq!(lib.track_id_by_source("mixxx", "7").unwrap(), Some(a));
        assert_eq!(lib.track_sources(a).unwrap().len(), 2);
        // Re-pointing an external id moves it to the other track.
        lib.set_track_source(b, "mixxx", "7").unwrap();
        assert_eq!(lib.track_id_by_source("mixxx", "7").unwrap(), Some(b));
    }

    #[test]
    fn stats_count_everything() {
        let lib = Library::open_in_memory().unwrap();
        let a = lib.insert_track(&Track::new("/a.mp3")).unwrap();
        lib.insert_track(&Track {
            missing: true,
            analyzed_at: Some(1),
            ..Track::new("/b.mp3")
        })
        .unwrap();
        lib.set_cues(a, &[Cue::hot_cue(0, 1.0), Cue::memory(2.0)])
            .unwrap();
        let s = lib.stats().unwrap();
        assert_eq!((s.tracks, s.missing, s.analyzed), (2, 1, 1));
        assert_eq!((s.hot_cues, s.cues), (1, 2));
    }
}

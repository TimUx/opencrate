-- SPDX-License-Identifier: GPL-3.0-or-later
-- OpenCrate library schema, version 1.
-- Conventions: times in seconds (REAL), timestamps as Unix seconds (INTEGER),
-- colours as 0xRRGGBB (INTEGER), key 0..23 (0-11 major C..B, 12-23 minor c..b).

CREATE TABLE tracks (
    id            INTEGER PRIMARY KEY,
    path          TEXT    NOT NULL UNIQUE,
    title         TEXT    NOT NULL DEFAULT '',
    artist        TEXT    NOT NULL DEFAULT '',
    album         TEXT    NOT NULL DEFAULT '',
    genre         TEXT    NOT NULL DEFAULT '',
    comment       TEXT    NOT NULL DEFAULT '',
    year          INTEGER,
    track_no      INTEGER,
    duration_sec  REAL,
    bitrate       INTEGER,                -- kbit/s
    samplerate    INTEGER,                -- Hz
    file_size     INTEGER,                -- bytes
    file_mtime    INTEGER,                -- Unix seconds
    bpm           REAL,
    bpm_locked    INTEGER NOT NULL DEFAULT 0 CHECK (bpm_locked IN (0, 1)),
    key           INTEGER CHECK (key BETWEEN 0 AND 23),
    rating        INTEGER NOT NULL DEFAULT 0 CHECK (rating BETWEEN 0 AND 5),
    color         INTEGER CHECK (color BETWEEN 0 AND 16777215),
    date_added    INTEGER NOT NULL,
    analyzed_at   INTEGER,
    missing       INTEGER NOT NULL DEFAULT 0 CHECK (missing IN (0, 1))
);
CREATE INDEX tracks_artist_title ON tracks (artist, title);
CREATE INDEX tracks_bpm ON tracks (bpm);
CREATE INDEX tracks_key ON tracks (key);

CREATE TABLE cues (
    id          INTEGER PRIMARY KEY,
    track_id    INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    kind        TEXT    NOT NULL
                CHECK (kind IN ('hotcue', 'memory', 'loop', 'load', 'fade_in', 'fade_out')),
    slot        INTEGER CHECK (slot BETWEEN 0 AND 7),
    start_sec   REAL    NOT NULL,
    length_sec  REAL    NOT NULL DEFAULT 0 CHECK (length_sec >= 0),
    label       TEXT    NOT NULL DEFAULT '',
    color       INTEGER CHECK (color BETWEEN 0 AND 16777215)
);
CREATE INDEX cues_track ON cues (track_id, start_sec);
-- A pad (slot) holds at most one cue per track.
CREATE UNIQUE INDEX cues_track_slot ON cues (track_id, slot) WHERE slot IS NOT NULL;

-- Beatgrid: one row = constant tempo; several rows = tempo changes (Mixxx BeatMap,
-- Rekordbox TEMPO list). Each marker is a beat at `position_sec`, valid until the next marker.
CREATE TABLE beat_markers (
    track_id      INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    position_sec  REAL    NOT NULL,
    bpm           REAL    NOT NULL CHECK (bpm > 0),
    beat_in_bar   INTEGER NOT NULL DEFAULT 1 CHECK (beat_in_bar BETWEEN 1 AND 4),
    PRIMARY KEY (track_id, position_sec)
) WITHOUT ROWID;

CREATE TABLE waveforms (
    track_id  INTEGER PRIMARY KEY REFERENCES tracks (id) ON DELETE CASCADE,
    version   INTEGER NOT NULL,
    overview  BLOB    NOT NULL,
    detail    BLOB    NOT NULL
);

-- Where a track came from, so a re-import updates instead of duplicating.
CREATE TABLE track_sources (
    track_id     INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    app          TEXT    NOT NULL,   -- 'mixxx', 'traktor', 'rekordbox', 'm3u', …
    external_id  TEXT    NOT NULL,   -- the source application's id or path key
    imported_at  INTEGER NOT NULL,
    PRIMARY KEY (app, external_id)
);
CREATE INDEX track_sources_track ON track_sources (track_id);

CREATE TABLE nodes (
    id         INTEGER PRIMARY KEY,
    parent_id  INTEGER REFERENCES nodes (id) ON DELETE CASCADE,
    name       TEXT    NOT NULL,
    kind       TEXT    NOT NULL CHECK (kind IN ('folder', 'playlist', 'crate')),
    position   INTEGER NOT NULL
);
CREATE INDEX nodes_parent ON nodes (parent_id, position);

-- Playlists may contain a track several times, so the key is the position.
CREATE TABLE node_tracks (
    node_id   INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    track_id  INTEGER NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    PRIMARY KEY (node_id, position)
) WITHOUT ROWID;
CREATE INDEX node_tracks_track ON node_tracks (track_id);

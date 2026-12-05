-- SPDX-License-Identifier: GPL-3.0-or-later
-- Smart playlists (approved 2026-12-05): a playlist whose tracks follow rules. The node stays a
-- normal 'playlist'; `node_tracks` holds the last result, so exports and older readers see an
-- ordinary playlist. `rules` is JSON, see `smart.rs`.
CREATE TABLE smart_rules (
    node_id  INTEGER PRIMARY KEY REFERENCES nodes (id) ON DELETE CASCADE,
    rules    TEXT    NOT NULL
);

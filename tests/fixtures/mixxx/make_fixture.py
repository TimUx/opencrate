#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Builds tests/fixtures/mixxx/mixxxdb.sqlite.

The schema is created exactly like Mixxx does it: by applying every revision of Mixxx's
`res/schema.xml` in order. Usage:

    python3 make_fixture.py <path/to/mixxx/res/schema.xml>

The test data below is what `crates/opencrate-core/tests/import_mixxx.rs` expects.
"""

import sqlite3
import struct
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

OUT = Path(__file__).with_name("mixxxdb.sqlite")


def sql_text(elem):
    """Text of an <sql> element without XML comments (ElementTree drops them, keep tails)."""
    parts = [elem.text or ""]
    for child in elem:
        parts.append(child.tail or "")
    return "".join(parts)


def create_schema(conn, schema_xml):
    root = ET.parse(schema_xml).getroot()
    version = 0
    for rev in root.findall("revision"):
        sql = rev.find("sql")
        if sql is not None:
            conn.executescript(sql_text(sql))
        version = int(rev.get("version"))
    conn.execute(
        "INSERT OR REPLACE INTO settings (name, value) VALUES ('mixxx.schema.version', ?)",
        (str(version),),
    )
    return version


# ---- protobuf encoding (mixxx.track.io.BeatGrid / BeatMap) ------------------------------------

def varint(v):
    v &= (1 << 64) - 1
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def field(num, wire, payload):
    return varint(num << 3 | wire) + payload


def message(num, data):
    return field(num, 2, varint(len(data)) + data)


def beat(frame):
    return field(1, 0, varint(frame))


def beat_grid(bpm, first_frame):
    bpm_msg = field(1, 1, struct.pack("<d", bpm))
    return message(1, bpm_msg) + message(2, beat(first_frame))


def beat_map(frames):
    return b"".join(message(1, beat(f)) for f in frames)


# ---- test data --------------------------------------------------------------------------------

def add_track(conn, path, samplerate, **cols):
    loc = conn.execute(
        "INSERT INTO track_locations (location, filename, directory, filesize, fs_deleted, "
        "needs_verification) VALUES (?, ?, ?, ?, 0, 0)",
        (path, path.rsplit("/", 1)[1], path.rsplit("/", 1)[0], cols.pop("filesize", 0)),
    ).lastrowid
    cols.update(location=loc, samplerate=samplerate)
    cols.setdefault("mixxx_deleted", 0)
    names = ", ".join(cols)
    marks = ", ".join("?" for _ in cols)
    return conn.execute(
        f"INSERT INTO library ({names}) VALUES ({marks})", tuple(cols.values())
    ).lastrowid


def add_cue(conn, track_id, samplerate, type_, sec, length_sec=0.0, hotcue=-1, label="",
            color=0xFF0000):
    # position/length are engine samples (stereo): seconds * samplerate * 2
    conn.execute(
        "INSERT INTO cues (track_id, type, position, length, hotcue, label, color) "
        "VALUES (?, ?, ?, ?, ?, ?, ?)",
        (track_id, type_, sec * samplerate * 2, length_sec * samplerate * 2, hotcue, label,
         color),
    )


HOT, MAIN, BEAT, LOOP, JUMP, INTRO, OUTRO, N60DB = 1, 2, 3, 4, 5, 6, 7, 8


def fill(conn):
    t1 = add_track(
        conn, "/music/House/Artist A - Track One.mp3", 44100,
        title="Track One", artist="Artist A", album="Album A", year="2019-05-01",
        genre="House", tracknumber="3/12", comment="warm-up", duration=372.5,
        bitrate=320, bpm=124.0, bpm_lock=1, key_id=22, rating=4, color=0xFF0000,
        datetime_added="2024-02-29 12:30:15", filesize=14_900_000,
        beats=beat_grid(124.0, 4410), beats_version="BeatGrid-2.0",
        beats_sub_version="",
    )
    add_cue(conn, t1, 44100, MAIN, 0.1)
    add_cue(conn, t1, 44100, HOT, 30.0, hotcue=0, label="Drop", color=0x32BE44)
    add_cue(conn, t1, 44100, HOT, 61.123, hotcue=7, color=0x0044FF)
    add_cue(conn, t1, 44100, LOOP, 90.0, length_sec=7.741935, hotcue=2, label="Loop 4")
    add_cue(conn, t1, 44100, HOT, 120.0, hotcue=12, label="Pad 13")  # beyond 8 pads
    add_cue(conn, t1, 44100, INTRO, 0.1, length_sec=15.0)
    add_cue(conn, t1, 44100, OUTRO, 340.0, length_sec=30.0)
    add_cue(conn, t1, 44100, N60DB, 0.0, length_sec=372.0)

    # 48 kHz, variable tempo: 32 beats at 120 BPM, then 32 beats at 128 BPM (whole frames).
    frames = [i * 24000 for i in range(32)]
    frames += [frames[-1] + round(i * 22500) for i in range(1, 33)]
    t2 = add_track(
        conn, "/music/Techno/Artist B - Tempo Change.flac", 48000,
        title="Tempo Change", artist="Artist B", genre="Techno", year="2021",
        duration=400.0, bitrate=900, bpm=124.0, key_id=1, rating=0,
        datetime_added="2023-01-01 00:00:00",
        beats=beat_map(frames), beats_version="BeatMap-1.0", beats_sub_version="",
    )
    add_cue(conn, t2, 48000, HOT, 15.5, hotcue=1, label="Break")

    t3 = add_track(
        conn, "/music/Misc/No Analysis.wav", 44100,
        title="No Analysis", artist="Artist C", duration=180.0, bitrate=1411, key_id=0,
        datetime_added="2022-06-15 08:00:00",
    )

    deleted = add_track(
        conn, "/music/Misc/Deleted.mp3", 44100, title="Deleted", mixxx_deleted=1,
    )

    def playlist(name, hidden, position, tracks):
        pid = conn.execute(
            "INSERT INTO Playlists (name, position, hidden, date_created, date_modified) "
            "VALUES (?, ?, ?, '2024-01-01', '2024-01-01')", (name, position, hidden),
        ).lastrowid
        for pos, tid in enumerate(tracks, 1):
            conn.execute(
                "INSERT INTO PlaylistTracks (playlist_id, track_id, position) VALUES (?, ?, ?)",
                (pid, tid, pos),
            )

    playlist("Auto DJ", 1, 0, [t1])
    playlist("2024-03-01 Set Log", 2, 1, [t2])
    playlist("Friday Set", 0, 3, [t2, t1, deleted, t2])
    playlist("Warm Up", 0, 2, [t3])

    cid = conn.execute("INSERT INTO crates (name) VALUES ('Peak Time')").lastrowid
    for tid in (t1, t2):
        conn.execute("INSERT INTO crate_tracks (crate_id, track_id) VALUES (?, ?)", (cid, tid))


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    OUT.unlink(missing_ok=True)
    conn = sqlite3.connect(OUT)
    version = create_schema(conn, sys.argv[1])
    fill(conn)
    conn.commit()
    conn.execute("VACUUM")
    conn.close()
    print(f"wrote {OUT} (Mixxx schema {version})")


if __name__ == "__main__":
    main()

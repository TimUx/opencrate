# Formats

Reference notes for every format OpenCrate reads or writes, with the source each statement was
verified against. Statements still marked **(unverified)** need a check with real files.

Internal conventions: times in **seconds (f64)**; key `0..=23` (0–11 C…B major, 12–23 c…b minor);
colours `0xRRGGBB`.

## Mixxx – `mixxxdb.sqlite`

Implementation: [`import/mixxx.rs`](../crates/opencrate-core/src/import/mixxx.rs).
Verified against the Mixxx sources (`main` branch, schema revision 40).

| OS | Path |
|---|---|
| Linux | `~/.mixxx/mixxxdb.sqlite` |
| Linux (Flatpak) | `~/.var/app/org.mixxx.Mixxx/.mixxx/mixxxdb.sqlite` |
| Windows | `%LOCALAPPDATA%\Mixxx\mixxxdb.sqlite` |
| macOS | `~/Library/Containers/org.mixxx.mixxx/Data/Library/Application Support/Mixxx/mixxxdb.sqlite` |

- OpenCrate copies the file (plus `-wal`/`-shm`) to a temp folder and opens the copy read-only.
- Schema version: `settings` row `mixxx.schema.version` (`res/schema.xml`). OpenCrate needs ≥ 31 (Mixxx 2.3).
- `library.location` is the **id** of `track_locations` (`trackdao.cpp`: `library.location = track_locations.id`);
  `track_locations.location` is the full path. Deleted tracks: `library.mixxx_deleted = 1`.
- Loosely typed text columns: `year` (`"2019"`, `"2019-05-01"`), `tracknumber` (`"3/12"`),
  `datetime_added` (`"YYYY-MM-DD HH:MM:SS"`). `duration` seconds, `bitrate` kbit/s, `rating` 0–5,
  `color` RGB or NULL, `bpm_lock` 0/1.
- `cues.position` / `cues.length` are **engine samples (stereo-interleaved)**, stored as REAL:
  seconds = value / (samplerate × 2) (`cuedao.cpp`: `toEngineSamplePos`, `lengthFrames * kEngineChannelOutputCount`).
  `hotcue` −1 = none, otherwise 0-based (Mixxx has up to 36). `color` RGB (`schema.xml` rev. 32).
- `cues.type` (`src/track/cueinfo.h`): 0 Invalid, 1 HotCue, 2 MainCue, 3 Beat (unused), 4 Loop,
  5 Jump, 6 Intro, 7 Outro, 8 N60dBSound (internal).
  Mapping: HotCue/Jump → hot cue (memory cue beyond pad 8, with warning), MainCue → load,
  Loop → loop, Intro → fade-in, Outro → fade-out (lengths kept), N60dBSound dropped.
- `library.beats` + `beats_version` (`src/proto/beats.proto`, `src/track/beats.cpp`):
  `BeatGrid-2.0` = `BeatGrid { Bpm bpm = 1 { double bpm = 1 }; Beat first_beat = 2 { int32 frame_position = 1 } }`;
  `BeatMap-1.0` = `BeatMap { repeated Beat beat = 1 }`. Positions are **frames** (per channel):
  seconds = frame / samplerate. BeatMaps are compressed into tempo markers (new marker when a beat
  deviates > 2 ms from the running tempo).
- `library.key_id` = `ChromaticKey` (`src/proto/keys.proto`): 0 invalid, 1–12 C…B major, 13–24 c…b minor
  → internal = `key_id − 1`.
- Playlists: `Playlists.hidden` (`playlistdao.h` `HiddenType`): 0 normal, 1 Auto DJ, 2 set log → only 0
  is imported, ordered by `position`; members `PlaylistTracks` ordered by `position`.
  Crates: `crates` + `crate_tracks`. Mixxx has no folders.
- Fixture: [`tests/fixtures/mixxx/make_fixture.py`](../tests/fixtures/mixxx/make_fixture.py) builds
  the schema by applying all revisions of Mixxx's `res/schema.xml`.

## Traktor NML

Implementation: [`import/traktor.rs`](../crates/opencrate-core/src/import/traktor.rs).
Sources: Mixxx `src/library/traktor/traktorfeature.cpp`; dj-data-converter
`src/converter/traktor/{cue,location,nml}.clj`; real Traktor files in the traktor-nml-utils test
fixtures (`collection.nml` VERSION 19, `collection_v4.nml` VERSION 20 / "Traktor Pro 4").

- `NML VERSION="19"` (Traktor 2/3) or `"20"` (Traktor Pro 4) → `HEAD COMPANY PROGRAM`, `MUSICFOLDERS`,
  `COLLECTION ENTRIES`, `SETS`, `PLAYLISTS`, `INDEXING`.
- `ENTRY TITLE ARTIST MODIFIED_DATE (yyyy/M/d) MODIFIED_TIME (s since midnight) AUDIO_ID LOCK LOCK_MODIFICATION_TIME ("2022-10-05T20:58:33")`.
  `LOCK="1"` is read as BPM/grid lock. **(meaning unverified – check with Traktor Pro 4)**
- `LOCATION VOLUME DIR FILE VOLUMEID`: `DIR` uses `/:` as separator and ends with `/:`
  (`/:Music/:House/:`). Windows: `VOLUME="E:"`; macOS: volume name, resolved as `/Volumes/<name>/…`
  (same as Mixxx).
- Playlist `PRIMARYKEY TYPE="TRACK" KEY` = `VOLUME + DIR + FILE`, e.g. `E:/:Music/:House/:a.mp3`
  (Mixxx resolves it this way).
- `ALBUM TITLE TRACK`; `INFO BITRATE` (bit/s) `GENRE COMMENT KEY` (text, Open Key like `1m`)
  `PLAYTIME` (s) `PLAYTIME_FLOAT` `RANKING` (0–255, 51 per star, as in Mixxx) `IMPORT_DATE` / `RELEASE_DATE` (yyyy/M/d)
  `COLOR` (index, mapping unknown – ignored) `FILESIZE` (unit unverified – ignored).
- `TEMPO BPM BPM_QUALITY`.
- `MUSICAL_KEY VALUE`: **0–11 major C…B, 12–23 minor c…b** – identical to OpenCrate's numbering.
  Verified with real Traktor Pro 4 entries that also carry Open Key text: `12m` ↔ 14 (Dm), `5d` ↔ 4 (E),
  `9d` ↔ 8 (Ab), `6d` ↔ 11 (B), `10m` ↔ 12 (Cm). Note: Mixxx's Traktor import treats the value as
  1-based `ChromaticKey`, which is off by one.
- `CUE_V2 NAME DISPL_ORDER TYPE START LEN REPEATS HOTCUE COLOR`: `START`/`LEN` in **milliseconds**;
  `TYPE` 0 cue, 1 fade-in, 2 fade-out, 3 load, 4 grid, 5 loop; `HOTCUE` −1 or 0–7; `COLOR="#RRGGBB"`
  (Traktor Pro 4); unnamed cues are called `n.n.`. Grid markers (`TYPE="4"`, usually `NAME="AutoGrid"`)
  contain `<GRID BPM="…"/>`; several grid markers = tempo changes.
- Smartlists (`NODE TYPE="SMARTLIST"`) have no static content and are skipped.
- The fixture [`collection_v20.nml`](../tests/fixtures/traktor/collection_v20.nml) is hand-written in
  Traktor Pro 4 layout; a real Traktor Pro 4 export is still needed for the export round trip.

## Rekordbox XML

Implementation: [`import/rekordbox.rs`](../crates/opencrate-core/src/import/rekordbox.rs).
Sources: AlphaTheta "XML file format for playlists sharing" (`xml_format_list.pdf`),
pyrekordbox `rbxml.py` and its rekordbox 6 fixture (`.testdata/rekordbox 6/database.xml`).

- `DJ_PLAYLISTS Version="1.0.0"` → `PRODUCT Name Version Company`, `COLLECTION Entries`, `PLAYLISTS`.
  Numbers are locale-independent (`.` as decimal separator).
- `TRACK TrackID Name Artist Composer Album Grouping Genre Kind Size (bytes) TotalTime (whole seconds)
  DiscNumber TrackNumber Year AverageBpm DateAdded (yyyy-mm-dd) BitRate (kbit/s) SampleRate (Hz)
  Comments PlayCount LastPlayed Rating Location Remixer Tonality Label Mix Colour`.
- `Location`: `file://localhost/` + percent-encoded path; Windows `file://localhost/C:/Music/…`.
- `Rating`: 0 / 51 / 102 / 153 / 204 / 255 = 0–5 stars. `Colour`: `0xRRGGBB`.
- `Tonality`: free text (`Fm`, `F#m`, or `8A` depending on the user's setting) – parsed in all notations.
- `TEMPO Inizio (s) Bpm Metro ("4/4") Battito (beat in bar 1–4)`: one per constant-tempo segment;
  dynamic grids have one per bar. Consecutive entries on the same grid are merged.
- `POSITION_MARK Name Type Start End Num`: seconds; `Type` 0 cue, 1 fade-in, 2 fade-out, 3 load, 4 loop;
  `Num` −1 memory cue, 0–7 hot cue A–H. `Red Green Blue` (hot cue colour) are not in the official
  spec but are read when present.
- `PLAYLISTS NODE Type="0"` folder (top `Name="ROOT" Count`), `Type="1"` playlist (`Entries`,
  `KeyType` 0 = TrackID, 1 = Location), entries `TRACK Key`.

## M3U / M3U8

Implementation: [`import/m3u.rs`](../crates/opencrate-core/src/import/m3u.rs).

- Optional `#EXTM3U` header, `#EXTINF:<seconds>,<artist> - <title>`, optional `#PLAYLIST:<name>`,
  one path per line; other `#` lines are ignored, stream URLs skipped.
- `.m3u8` is UTF-8 (BOM tolerated); `.m3u` is read as UTF-8 if valid, otherwise Latin-1.
- Relative paths are resolved against the playlist's folder; Windows paths (`E:\…`), UNC paths and
  `file://` URLs are accepted. The playlist name defaults to the file name.

## Key notations

| Internal | Classic | Camelot | Open Key |
|---|---|---|---|
| 0 | C | 8B | 1d |
| 9 | A | 11B | 4d |
| 21 | Am | 8A | 1m |
| 12 | Cm | 5A | 10m |

Implemented and tested in [`key.rs`](../crates/opencrate-core/src/key.rs).

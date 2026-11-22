# Formats

Reference notes for every format OpenCrate reads or writes. Statements marked **(unverified)**
come from the project brief and still have to be checked against the application's source code or
documentation in phase 3/4; each verified statement gets a source link.

Internal conventions: times in **seconds (f64)**; key as `0..=23` (0–11 C…B major, 12–23 c…b minor).

## Mixxx – `mixxxdb.sqlite`

Default locations:

| OS | Path |
|---|---|
| Linux | `~/.mixxx/mixxxdb.sqlite` |
| Linux (Flatpak) | `~/.var/app/org.mixxx.Mixxx/.mixxx/mixxxdb.sqlite` |
| Windows | `%LOCALAPPDATA%\Mixxx\mixxxdb.sqlite` |
| macOS | `~/Library/Containers/org.mixxx.mixxx/Data/Library/Application Support/Mixxx/mixxxdb.sqlite` |

Always opened read-only (`file:…?mode=ro`).

- `library`: metadata, `mixxx_deleted`, `bpm`, `key_id`, `rating`, `color`, `beats` + `beats_version`,
  `samplerate`, `duration`; joined to `track_locations` (`location` = full path). **(unverified)**
- `cues`: `track_id`, `type`, `position`, `length`, `hotcue` (−1 = none), `label`, `color`.
  `position`/`length` are **stereo sample positions** → seconds = value / (samplerate × 2). **(unverified)**
- Cue types: `mixxx::CueType` (HotCue, MainCue, Loop, Intro, Outro, …). **(unverified)**
- Beatgrid: protobuf BLOB – `BeatGrid-2.0` (BPM + first-beat frame), `BeatMap-1.0` (list of beat frames). **(unverified)**
- `key_id`: `ChromaticKey` enum, 1–12 major, 13–24 minor → internal = `key_id − 1`. **(unverified)**
- Playlists: `Playlists` (`hidden = 0` only; skip Auto DJ and set log) + `PlaylistTracks`;
  crates: `crates` + `crate_tracks`. **(unverified)**

## Traktor NML

- `NML VERSION="19"` → `HEAD`, `COLLECTION` (`ENTRY` with `LOCATION`, `ALBUM`, `INFO`, `TEMPO`,
  `MUSICAL_KEY`, `CUE_V2`), `PLAYLISTS` (nested `NODE TYPE="FOLDER"/"PLAYLIST"`, entries
  `PRIMARYKEY TYPE="TRACK" KEY="…"`). **(unverified)**
- Paths: `LOCATION VOLUME="E:"` (Windows) or volume name (macOS), `DIR="/:Music/:House/:"`
  (separator `/:`), `FILE="track.mp3"`. Playlist `KEY` = VOLUME + DIR + FILE. **(unverified)**
- `CUE_V2`: `START`/`LEN` in **milliseconds**; `TYPE` 0 cue, 1 fade-in, 2 fade-out, 3 load, 4 grid,
  5 loop; `HOTCUE` 0–7, −1 = none. Beatgrid = cue `TYPE="4"` ("AutoGrid") + `TEMPO BPM`. **(unverified)**
- `MUSICAL_KEY VALUE` 0–11 major, 12–23 minor (identical to the internal numbering). **(unverified)**
- Analysis lock flag so Traktor keeps the grid. **(unverified – flag to be identified)**

## Rekordbox XML

- `DJ_PLAYLISTS` → `PRODUCT`, `COLLECTION` (`TRACK` with `Location="file://localhost/…"`
  percent-encoded, `AverageBpm`, `Tonality`, `TotalTime`), children `TEMPO` (`Inizio`, `Bpm`,
  `Metro`, `Battito`) and `POSITION_MARK` (`Start`/`End` in seconds, `Num` 0–7 hot cue, −1 memory
  cue, `Type` 0 cue / 4 loop, colour `Red`/`Green`/`Blue`). **(unverified)**
- `PLAYLISTS` → `NODE Type="0"` folder, `Type="1"` playlist, entries `TRACK Key="TrackID"`. **(unverified)**

## M3U / M3U8

- Extended M3U: `#EXTM3U`, `#EXTINF:<seconds>,<artist> - <title>`, one path per line.
- `.m3u8` is always UTF-8; relative or absolute paths selectable on export.

## Key notations

| Internal | Classic | Camelot | Open Key |
|---|---|---|---|
| 0 | C | 8B | 1d |
| 9 | A | 11B | 4d |
| 21 | Am | 8A | 1m |
| 12 | Cm | 5A | 10m |

Implemented and tested in [`opencrate-core/src/key.rs`](../crates/opencrate-core/src/key.rs).

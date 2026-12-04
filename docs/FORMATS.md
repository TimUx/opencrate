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

### Export

Implementation: [`export/mixxx.rs`](../crates/opencrate-core/src/export/mixxx.rs). Writes a new
database `OpenCrate/Mixxx/mixxxdb.sqlite`. It is meant as a separate profile
(`mixxx --settingsPath <folder>`), so nobody's existing library is replaced.

- **Schema:** revision 39 (Mixxx 2.4/2.5). The SQL is generated from Mixxx's `res/schema.xml` by
  [`scripts/mixxx_schema.py`](../scripts/mixxx_schema.py).
  - Every revision has `min_compatible="3"`, so Mixxx 2.3 opens the file; newer versions migrate it.
  - Foreign keys are not enforced, as in Mixxx: the schema references the removed `library_old` table.
- **Tracks:** `track_locations` (location with `/`, directory, filename) and `library` rows.
  - Rating, colour and BPM are written as stored.
  - `key` is classic text and `key_id` is key + 1. Mixxx builds its key from the text when no
    `keys` blob is present (`trackdao.cpp` `setTrackKey`).
  - `header_parsed` = 1, and `source_synchronized_ms` = the file's modification time, so Mixxx
    does not re-import the tags.
- **Beatgrid:** one marker becomes `BeatGrid-2.0`; tempo changes become `BeatMap-1.0` with every
  beat up to the track end.
  - Mixxx needs the sample rate for both, as it does for cues. If the library has none, it is read
    from the file header; without it, cues and grid are left out with a warning.
  - `bpm_lock` is set together with the grid, so Mixxx does not re-analyse it.
- **Cues** (engine samples = seconds × rate × 2):
  - Hot cues keep pads 0–7. Memory cues and loops without a pad go to the next free pad from 8 on;
    the importer reads pads ≥ 8 back as memory cues.
  - Load → MainCue (also in `library.cuepoint`), fade-in → Intro, fade-out → Outro, with lengths.
  - Hot cues without a colour get Mixxx's default palette.
- **Lists:** Mixxx has no folders, so nested lists are named `Folder / List`. Crate names are made
  unique. Playlists are written with `hidden = 0`; Mixxx creates Auto DJ and the set log itself.
- **Copied files:** with copying, the music folder is registered in `directories`.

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

### Export

Implementation: [`export/traktor.rs`](../crates/opencrate-core/src/export/traktor.rs). Written in the
Traktor Pro 4 layout (`VERSION="20"`, `HEAD COMPANY="OpenCrate"`) for "Import Another Collection".

- `ENTRY MODIFIED_DATE MODIFIED_TIME [LOCK="1" LOCK_MODIFICATION_TIME] TITLE ARTIST`. The lock is set
  for tracks with BPM or grid. dj-data-converter tells users to "enable analysis lock" after importing
  its files, and real files carry `LOCK="1"` on analysed tracks. That `LOCK` is this lock is likely
  but **unverified**.
- `LOCATION DIR FILE VOLUME`; `VOLUMEID` only when given (`--volume-id`). Real Windows values are 8 hex
  digits (likely the volume serial). dj-data-converter writes no `VOLUMEID` either. Whether Traktor
  needs it is **unverified**.
- Not written: `AUDIO_ID` (Traktor's fingerprint), `INFO FLAGS` (undocumented bit field), `INFO COLOR`
  (unknown index), `FILESIZE` (unit unverified), `LOUDNESS`.
- `INFO KEY` is written as Open Key text (`1m`), `MUSICAL_KEY VALUE` as the 0-based number.
- Grid: one `CUE_V2 TYPE="4"` per tempo marker (first `AutoGrid`, then `Beat Marker`) with
  `<GRID BPM>`. Negative positions are moved forward by whole beats.
- Cues: hot cue / memory → `TYPE 0`, fade-in 1, fade-out 2, load 3, loop 5 (`LEN`), `HOTCUE` slot or −1,
  `NAME="n.n."` when unnamed, `COLOR="#RRGGBB"`. Fade lengths cannot be represented.
- Playlists: crates become playlists; `UUID` is a stable 32-hex hash of the playlist path, so a
  re-export updates the same playlist.
- MP3 offset: dj-data-converter advertises a "26 ms grid offset" correction for MP3 between Traktor and
  rekordbox, depending on the file's encoder header. Whether Mixxx and Traktor differ is **unverified**.
  `--mp3-offset-ms` shifts cues and grid of MP3 files if the acceptance test shows an offset.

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

### Export

Implementation: [`export/rekordbox.rs`](../crates/opencrate-core/src/export/rekordbox.rs).
`TrackID` 1…n, `Location` percent-encoded (unreserved characters, `/ : ! $ & ' ( ) * + , ; = @`
literal), `Kind` from the extension, times with 3 decimals (as rekordbox writes them), `TEMPO` per
marker with `Battito`, `POSITION_MARK Num` slot or −1 with `Red Green Blue` on pads only (memory-cue
colours are lost). Playlists use `KeyType="0"` (TrackID).

## Rekordbox USB (CDJ/XDJ device export)

Implementation: [`export/rekordbox_usb.rs`](../crates/opencrate-core/src/export/rekordbox_usb.rs)
and [`export/anlz.rs`](../crates/opencrate-core/src/export/anlz.rs). Sources:
- Deep Symmetry, "Rekordbox Export Structure Analysis" (djl-analysis.deepsymmetry.org), and the
  crate-digger Kaitai specs;
- rekordcrate (writer and test reader);
- python-prodj-link `usbanlz.py`;
- the real rekordbox exports in rekordcrate's test data.

- **Stick layout:** audio in `/Contents/…`, the database in `PIONEER/rekordbox/export.pdb`,
  analysis files in `PIONEER/USBANLZ/P###/########/ANLZ0000.DAT|.EXT`. The folder is derived from
  the device path (rekordcrate `anlz_folder`), which is also stored as the track's `analyze_path`.
- **`export.pdb`** is written with [rekordcrate](https://github.com/Holzhaus/rekordcrate) (MPL-2.0),
  pinned to commit `82a6077`, because the writer is not on crates.io yet. Per track it writes
  title, artist, album, genre, key (classic text), comment, BPM, bitrate, sample rate, length,
  size, track number, year, rating, colour (nearest of the 8 rekordbox colours), file type and
  date added. Folders and playlists are kept; crates become playlists.
- **ANLZ files** (written by OpenCrate, big-endian sections):

  | File | Section | Content |
  |---|---|---|
  | DAT | `PPTH` | device path (UTF-16BE + NUL) |
  | DAT | `PVBR` | 401 × u32; zeros, last = file size for MP3 (as rekordbox does for CBR). A real VBR seek index is **not** computed yet |
  | DAT | `PQTZ` | one entry per beat: bar position, centi-BPM, ms |
  | DAT | `PWAV` / `PWV2` | monochrome previews: 400 columns (height 0–31 + "whiteness" 0–7) / 100 columns (0–15) |
  | DAT+EXT | `PCOB` | hot cues (`hot_cue` 1–8) / memory cues: `PCPT` entries of 56 bytes, constant `0x00010000`, prev/next order, type 1 point / 2 loop, ms, loop end (`0xFFFFFFFF` without loop) |
  | EXT | `PWV3` | monochrome detail, 150 points/s |
  | EXT | `PCO2` | `PCP2` entries with name (UTF-16BE, length 0 when empty), memory cue colour (1–8), hot cue palette index (1–62) + RGB |
  | EXT | `PWV5` | colour detail, 2 bytes/point: red = bass, green = mids, blue = treble (3 bits each), height 5 bits |

  Not written: `PWV4` (colour preview), `PQT2`, `PSSI` (phrases). Players then show the
  monochrome preview.
  - `PVBR` holds no real seek index for VBR MP3s: real rekordbox data only shows the CBR case.
  - Only two of `PWV4`'s six channels are understood (Deep Symmetry's analysis). Both stay open
    until real rekordbox exports with these cases are available.
- **Artwork:** the front cover embedded in the file's tags, else `cover`/`folder`/`front`/`album`
  `.jpg|.jpeg|.png` next to the file. rekordcrate (feature `artwork`, which uses the `image`
  crate, MIT/Apache-2.0) writes it as an 80×80 `a{id}.jpg` and a 240×240 `a{id}_m.jpg` under
  `PIONEER/Artwork/`. Identical images share one artwork row.
- **Cue mapping:**
  - Memory cues, loops without a pad and the load cue become memory cues.
  - Hot cues and loops on pads 1–8 stay hot cues.
  - Fade markers are dropped, since the players have no equivalent.
- **Safety:** if `PIONEER/rekordbox` exists without OpenCrate's marker
  (`PIONEER/rekordbox/OPENCRATE.txt`), the export is refused. Its own earlier export is replaced.
- **Unverified:** behaviour on real players. The structure is checked with rekordcrate's readers,
  not on hardware.

## Serato DJ (drive export)

Implementation: [`export/serato.rs`](../crates/opencrate-core/src/export/serato.rs). Sources:
- Jan Holthuis, [serato-tags](https://github.com/Holzhaus/serato-tags) (MIT): documentation and
  sample files of the tag formats;
- Mixxx `src/track/serato/` (reading and writing of the same tags, incl. timing offsets) and
  `src/library/serato/` (database and crate reader).

Serato keeps cues, loops, track colour, BPM lock and beatgrid **in the audio files**, and crates
in `_Serato_/` at the root of the drive the files are on. `--out` is therefore the drive root;
paths are stored relative to it (`Music/Artist/track.mp3`, `/` as separator).

- **Files:** tags are written only into the copies (`--copy-files`). Without copying, only crates
  and `database V2` are written, unless `--serato-tag-originals` (desktop: "write into the
  original files") explicitly allows changing the originals on the drive. Only files on that
  drive can be referenced. Copies get the source's modification time back after tagging, so the
  next export copies only files that really changed (sizes differ because of the tags).
- **Tags** (written with [lofty](https://github.com/Serial-ATA/lofty-rs), MIT/Apache-2.0):

  | Container | Where | Values |
  |---|---|---|
  | MP3, AIFF | ID3v2 `GEOB` frames (an ID3v2.3 tag stays v2.3) | `Serato Markers2`, `Serato Markers_`, `Serato BeatGrid` |
  | MP4/M4A | freeform atoms `----:com.serato.dj:…` | `markersv2`, `markers`, `beatgrid` (base64 of the GEOB block) |
  | FLAC | Vorbis comments | `SERATO_MARKERS_V2`, `SERATO_BEATGRID` |
  | Ogg, WAV, others | – | not written (warning); crates still work |

  - `Serato Markers2`: `01 01` + base64 (no padding, line feed every 72 characters, Serato's
    "drop the last character" quirk) of the entries `COLOR`, `CUE` (index, ms, RGB, name),
    `LOOP` (index, start, end, name), `BPMLOCK`; padded with zeros to at least 470 bytes.
  - `Serato Markers_`: the older fixed table (5 cues, 9 loops; ID3 in the 7-bit "serato32"
    encoding). Serato prefers it over Markers2 and, for MP4, only reads cues that are also in it,
    so it is always written to match.
  - `Serato BeatGrid`: markers with position (s, f32) and beats to the next marker, the last one
    with the BPM. Every marker is moved forward to its next downbeat (Serato draws bars from the
    markers).
  - Existing Serato values in the file are replaced; others (e.g. `Serato Overview`) stay.
- **Cue mapping:**
  - Hot cues keep their pad (1–8); memory cues fill the free pads.
  - Loops become saved loops (8): loops on a pad keep that number, others fill free slots.
  - Load cue and fades are dropped. Whatever does not fit is listed as a warning.
- **Colours:**
  - Hot cues: nearest of Serato DJ Pro's 18 displayed colours; the matching stored value is written
    (e.g. shown `#1FAD26` = stored `#00CC00`). Without a colour, Serato's default colour of the pad.
  - Track colour: stored value = library colour + `0x666666` (Serato shows the picker colour minus
    `0x666666`).
- **MP3 timing:** Serato positions of MP3 files include the decoder delay that OpenCrate (like
  Mixxx) trims: +26 ms at 44.1 kHz, +24 ms at 48 kHz (values measured by Mixxx). Other formats
  are not shifted. `--mp3-offset-ms` is applied on top.
- **`_Serato_/database V2`:** `vrsn` "2.0/Serato Scratch LIVE Database", one `otrk` per track
  with `ttyp`, `pfil`, `tsng`, `tart`, `talb`, `tgen`, `tcom`, `tkey`, `tbpm`, `ttyr`, `uadd`,
  `tadd`, `bbgl`. Field layout: `[4 ASCII tag][u32 BE length][data]`, text as UTF-16BE.
- **Crates:** `_Serato_/Subcrates/<Parent%%Child>.crate`, `vrsn` "1.0/Serato ScratchLive Crate",
  sort and column fields, one `otrk`/`ptrk` per track. Folders become crates with sub-crates;
  `%%` in names is shortened to `%`.
- **Safety:** an existing `_Serato_` folder without OpenCrate's marker (`_Serato_/OPENCRATE.txt`)
  stops the export. The marker lists the crate files OpenCrate wrote, so a later export
  replaces `database V2` and exactly those crates; other crates and Serato's own files stay.
- **Unverified:** behaviour in Serato DJ itself. Checked by decoding the tags with an
  independent decoder (test) and reading the files with mutagen, not in Serato.

## Engine DJ (drive export)

Implementation: [`export/engine.rs`](../crates/opencrate-core/src/export/engine.rs). Source:
[libdjinterop](https://github.com/xsco/libdjinterop) (LGPL-3.0-or-later), used as reference only.
Mixxx uses the same library for its Engine export.

- **Layout:** `Engine Library/Database2/m.db` at the drive root (`--out`). Track paths are
  relative to the `Engine Library` folder: copied files in `<drive>/Music/…` become
  `../Music/Artist/track.mp3`. Only files on that drive can be referenced.
- **Schema:** selectable (`--engine-schema`, desktop: "Firmware / Engine version"), default 3.0.2.
  Players cannot read newer schemas than their firmware knows.

  | Schema | Engine DJ | Performance data |
  |---|---|---|
  | 2.18.0 | 2.0 – 2.1 | in `Track` |
  | 2.20.1 / 2.20.2 / 2.20.3 | 2.2 – 2.3 / 2.4 / 3.0 | in `Track` |
  | 2.21.0 / 2.21.1 / 2.21.2 | 3.1 – 3.4 / 4.0.0 / 4.0.1 | in `Track` |
  | 3.0.0 / 3.0.1 / 3.0.2 | 4.1 – 4.2 / 4.3 / 4.5 and 5.x | in table `PerformanceData` |

  Schema 2.x also has a view `PerformanceData` over `Track`. The writer fills exactly the columns
  each schema's `Track` table has.
- **Schema files:** `engine_schema/<version>.sql` are generated by `scripts/engine_schema.py` from
  libdjinterop's `schema_*.cpp`. The script checks every one, up to whitespace, against the empty
  databases of real Engine DJ Desktop and SC5000 firmware versions in libdjinterop's test data:
  54 databases from Engine 2.0 to 5.0.
  - The schema's triggers maintain the playlist order (`nextListId`) and, in schema 3, create the
    `PerformanceData` row of each track.
- **Information:** a random UUID, version 3.0.2. As in libdjinterop, there is one empty
  `AlbumArt` row (`id = 1`) that tracks reference as "no artwork".
- **Track:**
  - Basic tags: title, artist, album, genre, comment, year, track number, file size, bitrate.
  - `length` in seconds; `bpm` as an integer and `bpmAnalyzed` exact.
  - `key` in Engine's numbering (circle of fifths: 0 = C, 1 = Am, 2 = G, …).
  - Rating 0–100 (stars × 20); dates as Unix seconds.
  - `isBeatGridLocked` comes from the export option.
- **PerformanceData:** blobs are zlib-compressed (`u32 BE` length + zlib stream), except `loops`.
  Positions are in samples.

  | Blob | Content |
  |---|---|
  | `trackData` | sample rate (f64), sample count (i64), key (i32), 3 × average loudness (0 = unknown) |
  | `beatData` | sample rate, sample count, "grid set", default and adjusted grid (identical), 9 zero bytes. Markers (little-endian): sample offset, beat index, beats to the next marker. Index 0, 4, 8 … are downbeats; the first marker is at index −4 (before the start), the last one after the end – like libdjinterop's `normalize_beatgrid` |
  | `quickCues` | 8 × (label, sample offset or −1, ARGB), main cue (adjusted = default) |
  | `loops` | not compressed, little-endian: 8 × (label, start, end, start set, end set, ARGB) |
  | `overviewWaveFormData` | 1024 points (low, mid, high) from OpenCrate's waveform, samples per point rounded like Engine (multiple of sample rate / 105) |

- **Cue mapping:** as for Serato (8 pads, 8 saved loops; memory cues fill free pads). The main
  cue is the load cue, otherwise the first hot cue. Cues without a colour get a default pad
  colour.
- **Playlists:** folders and playlists become nested playlists. Crates become playlists. `;` in
  names becomes `,`. A track appears at most once per playlist (Engine's constraint).
- **Safety:** an `Engine Library` folder without OpenCrate's marker (`Engine Library/OPENCRATE.txt`)
  stops the export. OpenCrate replaces its own `Database2` folder completely, including any
  history the player added.
- **Unverified:** behaviour on players and in Engine DJ Desktop. MP3 cue positions are written
  without an offset, like Mixxx does.

## Music folder (audio files)

Implementation: [`import/folder.rs`](../crates/opencrate-core/src/import/folder.rs). Import only.

- Extensions: `mp3`, `flac`, `wav`, `aif`, `aiff`, `m4a`, `mp4`, `aac`, `alac`, `ogg` (the formats
  the analysis decodes), case-insensitive. Hidden files/folders (`.name`) are skipped; symbolic
  links to folders are not followed, links to files are.
- Tags via [lofty](https://github.com/Serial-ATA/lofty-rs), primary tag first: title, artist,
  album, genre, comment, year (`Year` or recording date), track number, BPM (`Bpm`, else
  `IntegerBpm`; 20–400), initial key (classic, Camelot or Open Key). Duration, bitrate, sample rate,
  size and modification time from the file. No cues: tags of other DJ programs (Serato markers,
  Traktor/Rekordbox data in tags) are not read yet.
- Without a title tag the file name is used; `Artist - Title` is split when there is no artist tag.
- Lists (`--lists`): `tree` (default) – every folder with audio files becomes a crate, a folder with
  sub-folders becomes a folder whose first child is a crate with its own files; `single` – one crate
  named after the folder; `none` – tracks only. Entries are sorted naturally (`2` before `10`).
- Source id is the absolute path, so importing the folder again updates the tracks and replaces the
  crates' contents with the folder's current files.

## M3U / M3U8

Implementation: [`import/m3u.rs`](../crates/opencrate-core/src/import/m3u.rs).

- Optional `#EXTM3U` header, `#EXTINF:<seconds>,<artist> - <title>`, optional `#PLAYLIST:<name>`,
  one path per line; other `#` lines are ignored, stream URLs skipped.
- `.m3u8` is UTF-8 (BOM tolerated); `.m3u` is read as UTF-8 if valid, otherwise Latin-1.
- Relative paths are resolved against the playlist's folder; Windows paths (`E:\…`), UNC paths and
  `file://` URLs are accepted. The playlist name defaults to the file name.

### Export

Implementation: [`export/m3u.rs`](../crates/opencrate-core/src/export/m3u.rs). One UTF-8 `.m3u8` per
playlist/crate in `<export dir>/Playlists/`, folders as sub-folders, `#EXTM3U`, `#PLAYLIST:<name>`,
`#EXTINF:<s>,<artist> - <title>`. Paths are relative to the playlist file when the files were copied
(same volume), otherwise absolute; target-OS separators, CRLF for Windows.

## USB export layout

```
<stick>/
  Music/<Artist>/<file>          (--copy-files; or Music/<Playlist>/, or Music/)
  OpenCrate/traktor.nml          (or rekordbox.xml, or Playlists/…/*.m3u8)
  OpenCrate/LIESMICH.txt         (German instructions)
  OpenCrate/README.txt           (English instructions)
```

File and folder names are made FAT32/exFAT/NTFS-safe (`<>:"/\|?*` and control characters → `_`,
no trailing dots/spaces, no reserved names, ≤ 120 characters). Collisions are detected
case-insensitively and resolved with ` (2)`, ` (3)`, …. A file is copied only if size or modification
time (± 2 s, FAT resolution) differ; copies go through `<name>.opencrate-part` and are renamed when
complete.

## Key notations

| Internal | Classic | Camelot | Open Key |
|---|---|---|---|
| 0 | C | 8B | 1d |
| 9 | A | 11B | 4d |
| 21 | Am | 8A | 1m |
| 12 | Cm | 5A | 10m |

Implemented and tested in [`key.rs`](../crates/opencrate-core/src/key.rs).

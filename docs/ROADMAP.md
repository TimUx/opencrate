# Roadmap

Legend: ✅ done · 🚧 in progress · ⬜ open · ⏸ deferred

## Phase 1 – Scaffold ✅

- ✅ Cargo workspace: `opencrate-core`, `opencrate-cli`, `src-tauri`
- ✅ Tauri 2 + Svelte 5 + TypeScript + Vite app shell (dark layout: sidebar, track list, track panel, 8 pads, status bar)
- ✅ i18n (German/English) from the start
- ✅ Lint/format: rustfmt, clippy (`-D warnings`), prettier, eslint, svelte-check
- ✅ License check for all Rust dependencies (`cargo deny`, [deny.toml](../deny.toml))
- ✅ LICENSE (GPL-3.0-or-later), SPDX headers, README, this roadmap, [FORMATS.md](FORMATS.md)
- ✅ Docker dev container with Tauri libraries and Vulkan GPU passthrough (`./dev.sh`)
- ✅ Compute backend probe: wgpu adapter listing + GPU compute self test (`opencrate gpu-info`)
- ✅ Key model (24 keys; classic / Camelot / Open Key; harmonic matches) with tests
- ✅ CI workflow (Rust, licenses, UI)

## Phase 2 – Core ✅

- ✅ Data model ([model.rs](../crates/opencrate-core/src/model.rs)): tracks, cues (hot cue / memory / loop / load / fade in/out, 8 slots), beat markers (constant and variable tempo), waveforms, track sources, folders/playlists/crates
- ✅ Library DB (SQLite via rusqlite, bundled) with append-only SQL migrations and `PRAGMA user_version` ([schema](../crates/opencrate-core/src/db/migrations/0001_initial.sql)); refuses libraries from newer versions
- ✅ API: track CRUD + word search, cue editing with slot uniqueness, beatgrid/waveform storage, source mapping for re-imports, tree operations (create, rename, move with cycle check, delete), playlist/crate track lists, statistics, nested transactions (savepoints)
- ✅ 25 unit tests (round trips, validation, cascades, atomicity)
- ✅ CLI `opencrate info` (`--library` / `OPENCRATE_LIBRARY`)

## Phase 3 – Importers ✅

- ✅ Shared pipeline: read-only parsers produce a preview (`ImportedLibrary` + summary + warnings); `apply` merges atomically (match by source id, then path; BPM lock respected; lists updated instead of duplicated; optional target folder)
- ✅ Mixxx (`mixxxdb.sqlite` via temporary copy): metadata, cues (stereo samples), BeatGrid/BeatMap protobuf, keys, playlists (no Auto DJ / set log), crates
- ✅ Traktor NML 19/20: locations (Windows/macOS), info, tempo, key (0-based, verified with real Traktor Pro 4 data), lock, CUE_V2 incl. grid markers and colours, folder tree
- ✅ Rekordbox XML: tracks, TEMPO (per-bar entries merged), POSITION_MARK, playlists by TrackID or Location
- ✅ M3U / M3U8 (extended info, relative/Windows/URL paths, Latin-1 fallback)
- ✅ Music folder: audio files read recursively (natural sort, hidden folders and folder links skipped), tags via lofty (title, artist, album, genre, comment, year, track number, BPM, key) and stream properties in parallel; folders become crates (per folder / one crate / none); title from "Artist - Title" file names; unreadable tags give a warning, not a skipped track. App: "Music folder" card with "Analyse new tracks" afterwards
- ✅ Fixtures in `tests/fixtures/` and integration tests; formats documented with sources in [FORMATS.md](FORMATS.md)
- ✅ CLI `opencrate import <folder|mixxx|traktor|rekordbox|m3u> [path] [--lists tree|single|none] [--into-folder] [--dry-run] [--json]`
- ⬜ Check against real files: your Mixxx library, a Traktor Pro 4 `collection.nml`, a rekordbox 6/7 XML export
- ⬜ Unverified: meaning of Traktor `LOCK`, Traktor `INFO COLOR` mapping

## Phase 4 – Exporters ✅

- ✅ Two-step pipeline like the importers: `export::plan` (preview: counts, files to copy, warnings) and `export::execute` (copy, write atomically, progress + cancel)
- ✅ Selection: whole library or chosen playlists/crates/folders, optional top-level folder
- ✅ Traktor NML (Traktor Pro 4 layout, `VERSION="20"`): entries incl. analysis lock (`LOCK="1"`), key, tempo, grid markers, cues with colours; crates become playlists; stable playlist UUIDs
- ✅ Rekordbox XML: tracks, TEMPO per grid segment, POSITION_MARK incl. hot cue colours
- ✅ M3U8 per playlist (folders as sub-folders), relative or absolute paths, CRLF for Windows
- ✅ Target paths for Windows (drive letter), macOS (volume name), Linux (mount point); prefix maps for files that are not copied; unmappable paths reported
- ✅ File copy to `Music/<Artist|Playlist>/` or flat: FAT/NTFS-safe names, case-insensitive collision handling, only new/changed files (size + mtime), `.opencrate-part` temp files
- ✅ `LIESMICH.txt` + `README.txt` with import instructions for the target program
- ✅ Round-trip tests Mixxx → library → Traktor/Rekordbox → import (cues and grid ± 1 ms), end-to-end copy tests
- ✅ CLI `opencrate export <traktor|rekordbox|m3u> [--out] [--target-os] [--volume] [--copy-files] [--layout] [--playlist …] [--map FROM=TO] [--mp3-offset-ms] [--dry-run] [--json]`
- ⬜ **Acceptance test with Traktor Pro 4** (real stick, real library) – verifies `LOCK` = analysis lock, whether a missing `VOLUMEID`/`AUDIO_ID` matters, and whether MP3 cues need an offset (`--mp3-offset-ms`)
- ⬜ Detect the stick's volume serial automatically for `VOLUMEID` (currently `--volume-id`)
- ⬜ Rekordbox import check with rekordbox 6/7

## Phase 5 – Analysis ✅

- ✅ Decoding (symphonia 0.6: MP3, FLAC, AAC/ALAC, Vorbis, WAV, AIFF), mono mix, streaming polyphase resampler to 22.05 kHz; MP4 encoder priming trimmed via the edit list
- ✅ Waveform: detail (150 points/s) + overview (1000 points), peak + bass/mid/high, format v1
- ✅ BPM: log-band spectral flux, autocorrelation with tempo prior, octave decision, phase-histogram refinement to 0.01 BPM, integer snapping; configurable range (default 85–175)
- ✅ Beatgrid: phase (calibrated, ~1 ms on test signals), downbeat from bass energy
- ✅ Key: tuning-corrected chromagram (55–2000 Hz), Temperley (default) or Krumhansl-Kessler profiles
- ✅ Library analysis: parallel (rayon), cancellable, progress, BPM lock respected, existing values kept unless `--overwrite`
- ✅ CPU backend (rustfft + rayon) and GPU backend (wgpu compute FFT, parity-tested against the CPU); benchmark: CPU is faster at these sizes and is the default
- ✅ Tests: drum loops at 87–174 BPM, all 24 keys from chord progressions, detuned audio, 3-band separation, encoded MP3/FLAC/M4A/OGG fixtures
- ✅ CLI `opencrate analyze <files> [--bench] | --library-tracks [--all] [--overwrite]`
- ⬜ Reference list of real tracks (BPM error < 0.5, key hit rate) – needs your music
- ⬜ GPU: shared-memory FFT and flux on the GPU (to make it worthwhile), batching several tracks
- ⬜ Variable tempo (multiple grid markers) for live recordings

## Phase 6 – User interface ✅

- ✅ Tauri command layer over the core (library, tree, tracks, cues, grid, waveform as raw bytes, import preview/apply, export preview/run, analysis); long jobs run in the background with progress events and cancel; playback via the asset protocol (scope limited to loaded tracks)
- ✅ Complete tags online: MusicBrainz search by artist/title, AcoustID fingerprints (rusty-chromaprint, first 120 s) for files without usable tags, known recording ids reused; original releases preferred over compilations/DJ mixes, genre from the release group; rate limits and 503 back-off; review per field (only empty fields and file-name titles preselected, nothing below 80 %); stored in the library only, one undo step; recording id kept as track source. CLI `opencrate tags [--apply] [--fingerprint]`. Every user enters their own AcoustID key in the settings (CLI: `--acoustid-key` / `OPENCRATE_ACOUSTID_KEY`); no key is built in
- ✅ IPC tests with Tauri's mock runtime, invoking every command with the UI's exact argument names and JSON shapes
- ✅ Sidebar: collection, folder/playlist/crate tree with nesting, inline rename (double-click/F2), context menu, drag & drop (move nodes, drop tracks onto lists)
- ✅ Track table: virtualised (fixed row height, only visible rows rendered), sortable, configurable columns (right-click the header), multi-select (Shift/Ctrl), quick search, BPM range, key filter, harmonic matching ("Matching" = key ± 1 and BPM ± 6 % of the loaded track), inline star rating, reorder by drag in playlists, context menu (add to list, remove, analyse, delete)
- ✅ Track panel: three-band waveform (zoomable detail with beatgrid and downbeats, overview with cues), scrubbing, playback, 8 coloured hot-cue pads (set/jump/rename/recolour/move/delete), memory cues, loops in beats, load cue, quantise, grid shift (±1/±10 ms), BPM edit, ½/×2, "1 here", tap tempo, BPM lock
- ✅ Metadata editor (right panel): tags, key, BPM, lock, rating, colour, comment, file info
- ✅ Import, export and analysis wizards with preview, warnings, progress and cancel; settings (language, key notation, BPM range, compute backend, shortcuts)
- ✅ Keyboard shortcuts (Space, 1–8, Shift+1–8, M, ←/→, ↑/↓, Enter, Ctrl+F, Ctrl+I, Ctrl+Z, Ctrl+Shift+Z/Ctrl+Y, Delete, F2); German and English
- ✅ Browser demo mode (no Tauri): an in-memory demo library, so the UI can be developed and tried with `npm run dev`
- ✅ Cover art: embedded front cover or cover file in the track's folder, scaled in the backend; shown in the track panel, the metadata editor and an optional table column (only read, never stored in the library)
- ✅ Column widths: drag a header's edge, double-click resets; saved with the settings; wide tables scroll sideways
- ✅ Undo/redo (Ctrl+Z, Ctrl+Shift+Z, buttons in the status bar) for every edit: metadata, rating, cues, beat grid, lists and folders, removing tracks. Recorded by temporary SQLite triggers on the app's connection (no schema change); updates revert only the changed columns; up to 100 steps; quick repeated edits of one object merge (grid nudges). Imports and analysis clear the history.
- ⬜ Check in the real desktop window on all three platforms (playback codecs depend on the system WebView)

## Phase 7 – Delivery ✅

- ✅ Release workflow on tags `v*` ([release.yml](../.github/workflows/release.yml), [RELEASING.md](RELEASING.md)):
  - Builds the app with `tauri-action` for Linux (AppImage with bundled GStreamer, deb), Windows (NSIS, MSI) and macOS (universal dmg).
  - Builds the CLI for all three; each binary is smoke-tested on its runner.
  - Draft release → upload → publish. 0.x versions are marked as pre-release.
- ✅ Version check (the tag must match `Cargo.toml` and `ui/package.json`) and `scripts/set-version.sh`.
- ✅ Manual run (`workflow_dispatch`) builds everything as workflow artifacts, without a release.
- ✅ actionlint (with shellcheck) in CI.
- ✅ Bundle metadata:
  - Identifier changed to `org.opencrate.desktop`, because a `.app` suffix conflicts on macOS.
  - The deb depends on the GStreamer plugins needed for playback.
  - macOS 11 is the minimum.
- ✅ First real runs on GitHub: v0.1.0, v0.2.0, v0.3.0, v0.3.1 and v0.3.2 published with installers for all three systems (the publish step now refuses releases without them).
- ⬜ Code signing (macOS notarisation, Windows Authenticode) and auto-update.

## Phase 8 – More formats 🚧

- ✅ Mixxx export: new `mixxxdb.sqlite` (schema 39) as a separate Mixxx profile, with cues, loops, intro/outro, beatgrid (BeatGrid/BeatMap), keys, ratings, colours, playlists and crates; sample rate read from the file when unknown; round-trip tests via the importer
- ✅ Serato export: `Serato Markers2`, `Serato Markers_` and `Serato BeatGrid` in MP3/AIFF (GEOB), M4A (freeform atoms) and FLAC (Vorbis comments) via lofty; `_Serato_/database V2` and crates (folders as sub-crates) on the drive; tags only in copies unless the originals are explicitly allowed; MP3 timing offset; refuses foreign `_Serato_` folders
- ⬜ Serato: test in Serato DJ. Not planned: `Serato Overview`/`Autotags` (Serato's own analysis fills them; a wrong auto-gain would be harmful), Ogg Vorbis (format undocumented)
- ✅ Engine DJ export: new `Engine Library/Database2/m.db`, schema 3.0.2 (Engine DJ 4.5/5.x) generated from libdjinterop and checked against real empty databases; tracks, performance data (beat grid, 8 hot cues, 8 loops, main cue, overview waveform), nested playlists; refuses foreign Engine libraries
- ✅ Engine DJ: all Database2 schemas 2.18.0 – 3.0.2 (Engine 2.0 – 5.x) selectable, each checked against real Engine databases
- ⬜ Engine DJ: test on players; album art (format unknown, no reference); MP3 offset check
- ✅ Rekordbox USB for CDJs/XDJs: `export.pdb` via rekordcrate (pinned commit), own ANLZ writer (path, beat grid, hot/memory cues with names and colours, monochrome + colour waveforms), files under `/Contents`, refuses foreign exports; checked with rekordcrate's readers
- 🚧 Hardware test: guide in docs/HARDWARE_TEST.md
- ✅ Rekordbox USB: artwork (embedded cover or cover file in the folder → `PIONEER/Artwork`)
- ⬜ Rekordbox USB: test on real players; VBR seek index (`PVBR`) and colour preview (`PWV4`) need real rekordbox exports with these cases as reference
- ⏸ Device Library Plus / OneLibrary (`PIONEER/rekordbox/exportLibrary.db`, read by CDJ-3000X, XDJ-AZ, OPUS-QUAD, OMNIS-DUO and the CDJ-3000 from firmware 3.15) – **deferred** (decided 2026-11-26). Findings:
  - The database is SQLite encrypted with SQLCipher 4, using one fixed AlphaTheta key for every device.
  - pyrekordbox (MIT) ships that key obfuscated; libdjinterop deliberately does not.
  - OpenCrate does not want to ship it either.
  - The rest would be straightforward: the schema is in libdjinterop's test data (`testdata/ref/onelibrary/v1/exportLibrary.db.sql`), the ANLZ files and `/Contents` are shared with the existing USB export, and writing would use rusqlite's `bundled-sqlcipher-vendored-openssl`.
  - Revisit if a key-free way appears, or with a key the user supplies.

## Phase 9 – Library tools 🚧

Planned on 2026-12-05, in this order. Items that need a database schema change are decided
separately before they are built.

- ✅ Relocate missing files: "Check all files" refreshes the missing flags; a folder search proposes new paths by name + size, name, size + type, or artist/title in the file name with the same duration (most similar folders first, alternatives selectable); applied as one undo step. Tools view, clickable "files missing" in the status bar, CLI `opencrate relocate <folder> [--apply]`
- ✅ Auto cues: from the stored grid and waveform (no decoding): 4-bar blocks, "full" when the bass reaches 55 % of the loudest block, runs under 8 bars merged; cues Intro (first downbeat), Drop/Drop 2… (bass comes in), Breakdown, Outro (bass leaves for good, else 16 bars before the end); coloured, on free pads only unless "replace"; never within 0.5 s of an own hot cue; one undo step. Context menu, optional after analysis, CLI `opencrate auto-cues`. Needs checking with real tracks
- ✅ Duplicates: same artist/title (normalised) within 2 s, or same file name + size; the richest copy (file present, cues, analysed, rating, bitrate) is proposed. Merging fills empty fields, takes the best rating, cues if the kept track has none, grid/waveform from an analysed copy of the same length, moves list entries and track sources, removes the copies from the library (not from disk); one undo step. Tools view, CLI `opencrate duplicates [--merge]`
- ✅ Edit several tracks at once in the metadata editor (artist, album, genre with suggestions, year, rating, colour, comment); mixed values shown as "(mixed)"; one undo step (`update_tracks`)
- ✅ Backups: `VACUUM INTO` into `backups/` next to the library; automatic once a day at start-up, before a schema upgrade (`before_schema_N`, still readable by the previous version) and before imports, merging duplicates and overwriting analyses (10 newest kept), manual ones kept; restore checks the file, backs up the current state first and reopens the library. Tools view, CLI `opencrate backup [--restore <file>]`
- ✅ Quality check: full decode at the file's rate; transcodes from a steep spectral edge (≥ 25 dB drop within 1 kHz above 11 kHz; flagged below 19.5 kHz for lossless, below 17 kHz for ≥ 256 kbit/s), clipping (≥ 30 runs of 3 full-scale samples per minute), truncation (> 3 s short), decode errors. Verified with ffmpeg-made transcodes. Report only, "Create crate" for the flagged tracks. Tools view, CLI `opencrate quality [--file]`
- ✅ Covers from the Cover Art Archive for tracks without one: release group found via the stored recording id or a sure search match (≥ 0.9), front-500 image cached in `covers/` next to the library (file name = hash of the audio path), used by `cover::find` after embedded and folder covers, so the table, panel and CDJ export get it. Tags view, CLI `opencrate covers`. Verified live
- ✅ Write tags into the audio files (approved 2026-12-05 as an explicit opt-in): selected tracks, confirmation listing the changed fields, library backup first; only set fields that differ; lofty split/merge keeps unknown frames, ID3v2.3 stays v2.3, WAV keeps RIFF INFO in step; MP3/AIFF/WAV/FLAC/M4A tested. Context menu, CLI `opencrate write-tags <ids> [--apply]`
- ✅ Watch folders (no file-system watcher, no new dependency): at start-up and every 15 minutes while the app runs, the folders are walked and only files whose path is not in the library are read and imported; their crates are appended to the existing ones (`ImportOptions::append_to_lists`); missing drives are skipped; backup before importing. Settings, CLI `opencrate watch <folders>` for cron
- ✅ Export profiles: all fields of the export view saved under a name in the UI settings; click loads, ▶ loads and exports, deleted lists are dropped on load
- ✅ Gig cues: read a played stick (rekordbox `export.pdb` + `PCO2`/`PCOB` cue lists of the ANLZ files, own parser; Engine DJ `m.db` copied to a temp folder, quickCues/loops blobs), match tracks by file name (also the FAT32-cleaned and " (2)"-numbered export names), else artist + title, duration within 3 s; stick cues at a known position (± 20 ms) are skipped, new ones added, a pad/loop slot holding another cue is taken over by the stick (name/colour kept if the player has none), library cues missing on the stick stay. The stick is only read (tested byte-equal). Preview per track, backup, one undo step. Tools view, CLI `opencrate gig-cues <stick> [--apply]`. Tested with OpenCrate-written sticks; not yet with sticks written by rekordbox/Engine themselves
- ✅ Smart playlists (schema migration 2, `smart_rules` table, approved 2026-12-05): a playlist node with JSON rules (text fields, BPM, key set, rating, year, length, added within N days, colour, in/not in a list, analysed; all/any; sort, limit); `node_tracks` holds the result, so every export sees a normal playlist. Refreshed at start-up, inside every undoable edit (same undo step), after jobs and before CLI exports; manual track edits refused; importers never merge into them; "turn into a normal playlist". Sidebar ✦, rule editor with live count
- ✅ Energy level 1–10 (schema migration 3, `tracks.energy`, approved 2026-12-05): heuristic from the stored waveform and BPM (loudness of the main parts 35 %, share of full bass 25 %, brightness 15 %, tempo 25 %, half-time BPM doubled); set by the analysis when empty (or with overwrite), "Estimate energy" in the context menu, editable in the metadata editor (also for several tracks), table column, smart playlist rule and sort, CLI `opencrate energy`. Calibrated on synthetic data only – needs checking with real libraries
- ✅ Set planner: ranks the next track by key (same 1, ±1/relative 0.9, +2 boost 0.5), tempo (within 8 %, half/double counts) and energy direction ↗ ↔ ↘ (45/30/25 %); tracks of the open list count as played, and the planner follows the loaded track (the previous one joins the played tracks). "Next track" in the table toolbar, CLI `opencrate next <id> [--energy up|hold|down]`
- ✖ Loudness (EBU R128) / auto gain – not wanted (decided 2026-12-05)

# Roadmap

Legend: ✅ done · 🚧 in progress · ⬜ open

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

## Phase 3 – Importers ⬜

- ⬜ Mixxx (`mixxxdb.sqlite`, read-only; cues, beatgrid protobuf, key, playlists, crates)
- ⬜ Traktor NML
- ⬜ Rekordbox XML
- ⬜ M3U / M3U8
- ⬜ Fixtures in `tests/fixtures/` for every format, verified against the programs' sources
- ⬜ CLI `opencrate import <format> <path>`

## Phase 4 – Exporters ⬜

- ⬜ Traktor NML (incl. analysis lock), Rekordbox XML, M3U
- ⬜ Path rewriting for target OS / USB volume, optional file copy (incremental, collision handling)
- ⬜ `LIESMICH.txt` with import instructions
- ⬜ Round-trip tests (cues ± 1 ms)
- ⬜ CLI `opencrate export traktor --target-os windows --volume E: --copy-files`

## Phase 5 – Analysis ⬜

- ⬜ Decoding (symphonia), mono mix, resampling to 22.05 kHz
- ⬜ Waveform overview + detail with 3 bands
- ⬜ BPM (spectral flux + autocorrelation), beatgrid phase
- ⬜ Key (chromagram + Krumhansl/Temperley profiles)
- ⬜ GPU path (wgpu compute: batched STFT, chroma, band filters) + CPU path (rustfft + rayon); benchmark both
- ⬜ Tests with synthetic signals (click tracks, chords); reference list of real tracks
- ⬜ CLI `opencrate analyze <file>`

## Phase 6 – User interface ⬜

- ⬜ Library tree (drag & drop, rename, nesting), virtualised track table (50k tracks)
- ⬜ Track panel: coloured waveform, beatgrid, playback, hot-cue pads, memory cues, loops, grid/BPM edit, tap tempo
- ⬜ Metadata/tag editor, import/export wizards with preview and warnings, keyboard shortcuts

## Phase 7 – Delivery ⬜

- ⬜ GitHub Actions with `tauri-action`: AppImage/deb, MSI/NSIS, dmg (universal); release on tags

## Phase 8 – More formats ⬜

- ⬜ Rekordbox USB / Device Library Plus, Serato, Engine DJ, Mixxx export

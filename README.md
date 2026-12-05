# OpenCrate

[![CI](https://github.com/TimUx/opencrate/actions/workflows/ci.yml/badge.svg)](https://github.com/TimUx/opencrate/actions/workflows/ci.yml)
[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**OpenCrate is a free, open-source DJ library manager for Linux, macOS and Windows.**

Import your library from one DJ application, organise playlists and crates, edit hot cues, loops
and beat grids, analyse tracks, then export everything to another DJ application or straight onto
a USB stick for club players. Export rewrites file paths for the target computer and copies the
audio files.

It was built for one job: prepare tracks, playlists and hot cues in **Mixxx**, put them on a stick
and play them in **Traktor Pro 4** on a friend's computer, with the cues still where they belong.

![OpenCrate main window: library, track panel with waveform and hot cues](docs/images/en/01-overview.png)

> **Status: early development.** Everything below works and is covered by tests, but most export
> formats have not yet been checked on real hardware or in the target programs. See the
> [roadmap](docs/ROADMAP.md).

**Documentation:** [User Guide](docs/USER_GUIDE.md) · [Benutzerhandbuch (Deutsch)](docs/HANDBUCH.md)
· [Formats](docs/FORMATS.md) · [Analysis](docs/ANALYSIS.md) · [Hardware test](docs/HARDWARE_TEST.md)

## Features

- **Import** a music folder straight from the audio files, or watch it for new files: tags, BPM and
  key are read, and the folder structure can become crates. Then analyse, set cues and export – no
  DJ program needed.
- **Import** from Mixxx, Traktor, Rekordbox XML and M3U, including:
  - tracks and metadata;
  - playlists, crates and folders;
  - hot cues with colours and names, memory cues and loops;
  - beat grids, keys and ratings.

  Re-importing updates tracks instead of duplicating them.
- **Organise:**
  - a nested tree of folders, playlists and crates with drag & drop;
  - a fast track table for 50 000+ tracks, with search, BPM and key filters and harmonic matching;
  - configurable, resizable columns and album covers.
- **Edit:**
  - three-band waveform with beat grid;
  - 8 hot-cue pads with names and colours;
  - memory cues, saved loops and load cue;
  - beat grid nudging, downbeat, ½ / ×2, tap tempo and BPM lock;
  - a metadata editor for one or many tracks, and missing tags completed online from MusicBrainz
    (AcoustID recognises files without tags by their sound) – reviewed field by field, never
    written into your files; missing covers from the Cover Art Archive;
  - undo / redo for every edit.
- **Analyse:** BPM, beat grid with downbeat, key and waveform, in parallel on all cores, with an
  optional GPU path. Auto cues mark intro, drops, breakdowns and outro on free pads.
- **Clean up:** find moved or renamed files again, merge tracks that are in the library twice, spot
  fake-quality, clipping or broken files, and restore one of the automatic daily backups.
- **Smart playlists:** lists that fill themselves by rules (genre, BPM, key, rating, date added …)
  and are exported as normal playlists.
- **Energy and set planner:** energy level 1–10 per track (estimated, editable) and suggestions
  for the next track by key, tempo and the energy direction you want.
- **Gig cues:** take the cues you set on CDJs/XDJs or Engine DJ players back from the played stick.
- **Export:**

  | Target | What you get |
  |---|---|
  | Desktop programs | Traktor NML, Rekordbox XML, M3U8, a new Mixxx profile |
  | Pioneer/AlphaTheta CDJ/XDJ players | USB stick with database, analysis files and album art |
  | Serato DJ | Crates and cues, written into copies of the files |
  | Engine DJ | Players with firmware 2.0 – 5.x |

  Paths are converted for Windows, macOS or Linux. Audio files are copied, and only new or changed
  files are copied again.
- **Safe by design:**
  - Other programs' libraries are only read; OpenCrate never writes to them.
  - Your audio files stay untouched. Serato's tags go into copies only, unless you explicitly allow
    the originals, and tags are written into your files only when you ask for it per selection.
  - Exports never overwrite folders that OpenCrate did not create itself.
- **German and English** interface, keyboard shortcuts throughout, and a command-line tool with the
  same functions.

| Track panel | Export to a USB stick |
|---|---|
| ![Track panel](docs/images/en/02-track-panel.png) | ![Export view](docs/images/en/08-export.png) |

## Supported formats

| Format | Import | Export |
|---|---|---|
| Music folder (MP3, FLAC, WAV, AIFF, M4A/AAC/ALAC, OGG) | ✔ (tags, folders → crates) | – |
| Mixxx (`mixxxdb.sqlite`) | ✔ | ✔ (new database / separate profile) |
| Traktor NML | ✔ | ✔ |
| Rekordbox XML | ✔ | ✔ |
| M3U / M3U8 | ✔ | ✔ |
| Rekordbox USB (CDJ/XDJ: `export.pdb` + ANLZ + artwork) | – | ✔ (not yet tested on players) |
| Serato DJ (tags in the files + `_Serato_` crates) | – | ✔ (not yet tested in Serato) |
| Engine DJ (`Engine Library/Database2/m.db`, Engine 2.0 – 5.x) | – | ✔ (not yet tested on players) |

Not supported: the encrypted rekordbox 6/7 database (`master.db`) and Device Library Plus /
OneLibrary sticks. Details, sources and known gaps for every format: [docs/FORMATS.md](docs/FORMATS.md).

## Download

Installers will be attached to each [GitHub release](https://github.com/TimUx/opencrate/releases):

| System | Packages |
|---|---|
| Windows | `.exe` / `.msi` |
| macOS | universal `.dmg` |
| Linux | AppImage / `.deb` |

Each release also carries the command-line tool `opencrate`. The builds are not code-signed yet, so
the first start has to be confirmed once (see the release notes). Until the first release, build
from source (see [Development](#development)).

## Quick start

1. **Import:** In the sidebar choose **Import**, pick the source and click **Read file** (or
   **Read folder**). Check the preview, then click **Import**.
   - **Music folder** takes audio files directly, no DJ program needed.
   - For Mixxx the default database path is filled in.
   - Quit Mixxx first, so all its changes are saved.
2. **Check:** Click tracks to see their waveform and cues. Run **Analyse** for tracks without BPM or
   key.
3. **Export:**
   1. Choose **Export** and the target program.
   2. Tick the playlists to export.
   3. Choose the stick as destination. For Traktor, Rekordbox XML and M3U8 also give the target
      computer's system and drive letter (e.g. `E:`).
   4. Tick **Copy audio files** and click **Export**.
4. **Import on the other side:** `OpenCrate/README.txt` on the stick explains the steps for the
   target program. For Traktor: *File → Import Another Collection → `E:\OpenCrate\traktor.nml`*.

The [User Guide](docs/USER_GUIDE.md) explains every view.

### Command line

```bash
opencrate info                               # library overview
opencrate import mixxx                       # default Mixxx location; --dry-run for a preview
opencrate import traktor collection.nml --into-folder Traktor
opencrate import folder ~/Music/New          # audio files; one crate per folder (--lists single|none)
# Three playlists to a USB stick for Traktor on Windows (stick mounted at /media/me/STICK):
opencrate export traktor --out /media/me/STICK --target-os windows --volume E: --copy-files \
    --playlist "Warm Up" --playlist "Friday Set" --playlist "Gigs/Peak Time"
opencrate export rekordbox-usb --out /media/me/STICK --copy-files --playlist "Friday Set"
opencrate export engine-dj --out /media/me/STICK --copy-files --engine-schema list
opencrate export m3u --out /media/me/STICK --copy-files --layout playlist
opencrate analyze track.mp3                  # print BPM, grid, key (library unchanged)
opencrate analyze --library-tracks           # analyse new library tracks (BPM lock respected)
opencrate tags                               # suggest missing tags from MusicBrainz; --apply stores them
opencrate relocate ~/Music --apply           # find missing files below a folder
opencrate duplicates                         # list tracks that are in the library twice; --merge
opencrate gig-cues /media/STICK              # cues set on the players during a gig; --apply takes them
opencrate energy                             # estimate the energy (1–10) of analysed tracks
opencrate next 42 --energy up                # what fits after track 42, with more energy
opencrate covers                             # download missing covers from the Cover Art Archive
```

The library lives in `<data dir>/OpenCrate/library.sqlite`:

| System | Data directory |
|---|---|
| Linux | `~/.local/share` |
| macOS | `~/Library/Application Support` |
| Windows | `%APPDATA%` |

`OPENCRATE_LIBRARY=/path/to/library.sqlite` selects another library, for the app and the CLI alike.

## Analysis and hardware acceleration

`opencrate analyze` decodes with symphonia (MP3, FLAC, AAC/ALAC, Vorbis, WAV, AIFF). It finds BPM,
the beat grid, the key and a three-band waveform. Details and measurements:
[docs/ANALYSIS.md](docs/ANALYSIS.md).

The spectra (STFT) run on one of two interchangeable backends:

- **CPU** via `rustfft` (SIMD: AVX/SSE/NEON) and `rayon`. This is the default, because it is the
  faster one at these FFT sizes.
- **GPU** via [wgpu](https://wgpu.rs) compute shaders:
  - Vulkan (Linux/Windows), Metal (macOS), DX12 (Windows); vendor-neutral, no CUDA needed.
  - Select it with `--backend gpu`.
  - Its results match the CPU's to within 1e-4.

Tracks are analysed in parallel on all cores; decoding is the most expensive stage.
- `opencrate gpu-info` lists the detected devices and runs a GPU self test.
- `opencrate analyze --bench <file>` compares both backends.

## Architecture

```
crates/opencrate-core   data model, library DB, importers/exporters, analysis (no GUI deps)
crates/opencrate-cli    `opencrate` command line (import / export / analyze)
src-tauri               Tauri 2 desktop app – thin command layer over the core
ui                      Svelte 5 + TypeScript + Vite frontend
tests/fixtures          sample files for every supported format
scripts                 schema generators, version bump, documentation screenshots
```

## Development

Everything runs inside a Docker dev container (Rust, Node, Tauri system libraries, Vulkan). The
host only needs Docker – plus the NVIDIA Container Toolkit for GPU access.

```bash
./dev.sh                          # shell inside the container
./dev.sh cargo test --workspace   # run the Rust tests
./dev.sh cargo run -p opencrate-cli -- gpu-info
./dev.sh bash -c "cd ui && npm install && npm run build"
./dev.sh cargo tauri dev          # start the app (X11 forwarded to the host display)
./dev.sh --cpu cargo test         # machine without an NVIDIA GPU
./dev.sh --rebuild                # rebuild the image
```

Notes:
- **`cargo tauri dev`** needs access to your X server. Allow it once per login:
  `xhost +si:localuser:$USER`.
- **Real library:** To test against one, mount a folder read-only into the container at
  `/test-data`: `OPENCRATE_TEST_DATA=~/Music ./dev.sh`.
- **UI only:** `./dev.sh bash -c "cd ui && npm run dev"` serves the interface with a demo library at
  http://localhost:1420, no Tauri backend needed.
- **Screenshots:** `node scripts/screenshots.mjs` retakes the documentation screenshots from that
  demo: `node scripts/screenshots.mjs "" "" en` for the English ones.
- **CI checks:**
  - Rust: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`,
    `cargo deny check licenses`.
  - UI: `npm run lint`, `npm run check`.
- **Releases:** see [docs/RELEASING.md](docs/RELEASING.md).

## Acknowledgements

OpenCrate builds on the reverse-engineering work of others, credited in detail in
[docs/FORMATS.md](docs/FORMATS.md):
- [rekordcrate](https://github.com/Holzhaus/rekordcrate) writes the CDJ database.
- The Engine DJ schemas come from [libdjinterop](https://github.com/xsco/libdjinterop).
- [MusicBrainz](https://musicbrainz.org) and [AcoustID](https://acoustid.org) provide the tag data,
  the [Cover Art Archive](https://coverartarchive.org) the covers;
  [rusty-chromaprint](https://github.com/darksv/rusty-chromaprint) computes the fingerprints.
- [lofty](https://github.com/Serial-ATA/lofty-rs) handles audio tags, and
  [symphonia](https://github.com/pdeljanov/Symphonia) decodes the audio.

## License

GPL-3.0-or-later – see [LICENSE](LICENSE). Every dependency is checked for GPL compatibility with
`cargo deny` ([deny.toml](deny.toml)).

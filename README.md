# OpenCrate

Free, open-source DJ library manager for **Linux, macOS and Windows**.

Import your library from one DJ application, organise playlists, crates and hot cues, analyse
tracks (BPM, beatgrid, key, waveform) and export everything to another DJ application – including
rewriting paths for a USB stick and copying the audio files.

Primary use case: prepare tracks, playlists and hot cues in **Mixxx**, put them on a USB stick and
import them into **Traktor Pro 4** on a friend's computer.

> Status: early development – see [docs/ROADMAP.md](docs/ROADMAP.md).

User guide (German, with screenshots): [docs/HANDBUCH.md](docs/HANDBUCH.md).

## Supported formats (planned for 1.0)

| Format | Import | Export |
|---|---|---|
| Mixxx (`mixxxdb.sqlite`) | ✔ | ✔ (new database / separate profile) |
| Traktor NML | ✔ | ✔ |
| Rekordbox XML | ✔ | ✔ |
| M3U / M3U8 | ✔ | ✔ |
| Rekordbox USB (CDJ/XDJ: `export.pdb` + ANLZ) | – | ✔ (not yet tested on players) |
| Serato DJ (tags in the files + `_Serato_` crates) | – | ✔ (not yet tested in Serato) |
| Engine DJ (`Engine Library/Database2/m.db`, Engine 2.0 – 5.x) | – | ✔ (not yet tested on players) |

Details on every format: [docs/FORMATS.md](docs/FORMATS.md).

### Command line

```bash
opencrate import mixxx                       # default Mixxx location; --dry-run for a preview
opencrate import traktor collection.nml --into-folder Traktor
# Three playlists to a USB stick for Traktor on Windows (stick mounted at /media/me/STICK):
opencrate export traktor --out /media/me/STICK --target-os windows --volume E: --copy-files \
    --playlist "Warm Up" --playlist "Friday Set" --playlist "Gigs/Peak Time"
opencrate export rekordbox --out ./export --target-os macos --map /home/me/Music=/Users/me/Music
opencrate export m3u --out /media/me/STICK --copy-files --layout playlist
opencrate analyze track.mp3                  # print BPM, grid, key (library unchanged)
opencrate analyze --library-tracks           # analyse new library tracks (BPM lock respected)
```

The export writes `OpenCrate/traktor.nml` (or `rekordbox.xml`, `Playlists/*.m3u8`) plus
`LIESMICH.txt`/`README.txt` with import instructions; copied audio goes to `Music/`.

## Download

Installers for Windows, macOS (universal) and Linux (AppImage, deb), plus the command-line tool, are
attached to each [GitHub release](https://github.com/TimUx/opencrate/releases). The builds are not
code-signed yet, so you have to confirm the first start (see the release notes). How releases are
made: [docs/RELEASING.md](docs/RELEASING.md).

## User interface

Dark, Mixo-style layout:
- **Sidebar:** collection and a folder/playlist/crate tree with drag & drop.
- **Track table:** virtualised, with search, BPM/key filters and harmonic matching.
- **Track panel:** three-band waveform with beatgrid, playback, 8 hot-cue pads, memory cues and
  loops, grid editing and tap tempo.
- **Metadata editor:** opens on the right.
- **Wizards:** import, export and analysis, each with a preview and warnings.
- **Languages:** German and English.

Run `./dev.sh bash -c "cd ui && npm run dev"` and open http://localhost:1420 in a browser to see the
interface with a demo library (no Tauri backend needed). `./dev.sh cargo tauri dev` runs the real
app.

## Architecture

```
crates/opencrate-core   data model, library DB, importers/exporters, analysis (no GUI deps)
crates/opencrate-cli    `opencrate` command line (import / export / analyze)
src-tauri               Tauri 2 desktop app – thin command layer over the core
ui                      Svelte 5 + TypeScript + Vite frontend
tests/fixtures          sample files for every supported format
```

### Analysis and hardware acceleration

`opencrate analyze` decodes with symphonia (MP3, FLAC, AAC/ALAC, Vorbis, WAV, AIFF) and finds BPM,
beatgrid, key and a three-band waveform. Details and measurements: [docs/ANALYSIS.md](docs/ANALYSIS.md).

The spectra (STFT) run on one of two interchangeable backends:

- **CPU** via `rustfft` (SIMD: AVX/SSE/NEON) and `rayon`. This is the default, because it is the
  faster one at these FFT sizes.
- **GPU** via [wgpu](https://wgpu.rs) compute shaders: Vulkan (Linux/Windows), Metal (macOS), DX12
  (Windows). Vendor-neutral, no CUDA needed. Select it with `--backend gpu`; it gives the same
  results within 1e-4.

Tracks are analysed in parallel on all cores; decoding is the most expensive stage.
`opencrate gpu-info` lists the detected devices and runs a GPU self test, and
`opencrate analyze --bench <file>` compares both backends.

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

For `cargo tauri dev` the container needs access to your X server, once per login:
`xhost +si:localuser:$USER`.

To test against a real library, mount a folder read-only into the container at `/test-data`:
`OPENCRATE_TEST_DATA=~/Music ./dev.sh`.

Checks run by CI: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`,
`cargo deny check licenses`, `npm run lint`, `npm run check`.

## License

GPL-3.0-or-later – see [LICENSE](LICENSE). All dependencies are checked for GPL compatibility
with `cargo deny` ([deny.toml](deny.toml)).

# OpenCrate

Free, open-source DJ library manager for **Linux, macOS and Windows**.

Import your library from one DJ application, organise playlists, crates and hot cues, analyse
tracks (BPM, beatgrid, key, waveform) and export everything to another DJ application – including
rewriting paths for a USB stick and copying the audio files.

Primary use case: prepare tracks, playlists and hot cues in **Mixxx**, put them on a USB stick and
import them into **Traktor Pro 4** on a friend's computer.

> Status: early development – see [docs/ROADMAP.md](docs/ROADMAP.md).

## Supported formats (planned for 1.0)

| Format | Import | Export |
|---|---|---|
| Mixxx (`mixxxdb.sqlite`) | ✔ | later |
| Traktor NML | ✔ | ✔ |
| Rekordbox XML | ✔ | ✔ |
| M3U / M3U8 | ✔ | ✔ |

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
```

The export writes `OpenCrate/traktor.nml` (or `rekordbox.xml`, `Playlists/*.m3u8`) plus
`LIESMICH.txt`/`README.txt` with import instructions; copied audio goes to `Music/`.

## Architecture

```
crates/opencrate-core   data model, library DB, importers/exporters, analysis (no GUI deps)
crates/opencrate-cli    `opencrate` command line (import / export / analyze)
src-tauri               Tauri 2 desktop app – thin command layer over the core
ui                      Svelte 5 + TypeScript + Vite frontend
tests/fixtures          sample files for every supported format
```

### Hardware-accelerated analysis

Track analysis uses two interchangeable compute paths, selected at runtime:

- **GPU** via [wgpu](https://wgpu.rs) compute shaders – Vulkan (Linux/Windows), Metal (macOS),
  DX12 (Windows). Vendor-neutral: NVIDIA, AMD, Intel and Apple GPUs, no CUDA install required.
  Used for the FFT-heavy stages (STFT for onset detection, chromagram, band-split waveform) on
  batches of tracks.
- **CPU** via `rustfft` (SIMD: AVX/SSE/NEON) parallelised over tracks with `rayon`.

Decoding always runs on the CPU in parallel. `opencrate gpu-info` lists the detected devices and
runs a small GPU self test.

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

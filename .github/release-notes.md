Free DJ library manager: import from Mixxx, Traktor, Rekordbox XML and M3U, manage playlists, hot cues, loops and beat grids, analyse BPM/key, and export to Traktor, Rekordbox XML, M3U8, Mixxx, Serato DJ, Engine DJ or a CDJ/XDJ USB stick – including the music files.

> **Early release (0.x).** The export formats are covered by tests, but most have not yet been checked on real players or in the target programs. Please report problems as [issues](https://github.com/TimUx/opencrate/issues).

## New in 0.3.1

A maintenance release: no new features, and the library format is the same as in 0.3.0.

- **Updated building blocks** – GPU analysis (wgpu 31), library database (SQLite), reading of audio tags and XML files, and the user interface tooling.
- **GPU analysis** – a job the graphics driver rejects or never finishes is now reported as an error, with a limit of 60 seconds.

> **Not tested on real hardware:** GPU analysis through DirectX 12 (Windows) and Metal (macOS) has only been built with wgpu 31, not run on a graphics card. Linux (Vulkan) was checked on an NVIDIA card. If you see problems, please open an [issue](https://github.com/TimUx/opencrate/issues).

Coming from 0.2 or older? See what is [new in 0.3.0](https://github.com/TimUx/opencrate/releases/tag/v0.3.0). The database is upgraded automatically on first start (a backup is made first).

## Downloads

| System | File |
|---|---|
| Windows 10/11 | `OpenCrate_…_x64-setup.exe` (installer) or `…_x64_en-US.msi` |
| macOS 11+ (Apple Silicon and Intel) | `OpenCrate_…_universal.dmg` |
| Linux | `OpenCrate_…_amd64.AppImage` (any distribution) or `…_amd64.deb` (Debian/Ubuntu) |
| Command line | `opencrate-cli-…` archives |

## First start

The builds are not code-signed yet:

- **Windows:** SmartScreen may warn – click *More info* → *Run anyway*.
- **macOS:** right-click the app → *Open* (once), or run `xattr -dr com.apple.quarantine /Applications/OpenCrate.app`.
- **Linux AppImage:** `chmod +x OpenCrate_*.AppImage`, then start it.

OpenCrate stores its library in `OpenCrate/library.sqlite` in your user data folder. It never changes the libraries of other DJ programs – it only reads them (Mixxx: from a temporary copy) and writes new export files.

Changes: see the commit history and [ROADMAP](https://github.com/TimUx/opencrate/blob/main/docs/ROADMAP.md).

Free DJ library manager: import from Mixxx, Traktor, Rekordbox XML and M3U, manage playlists, hot cues, loops and beat grids, analyse BPM/key, and export to Traktor, Rekordbox XML, M3U8, Mixxx, Serato DJ, Engine DJ or a CDJ/XDJ USB stick – including the music files.

> **Early release (0.x).** The export formats are covered by tests, but most have not yet been checked on real players or in the target programs. Please report problems as [issues](https://github.com/TimUx/opencrate/issues).

## New in 0.3.2

**Nothing changes for users.** The app does the same as 0.3.1 and the library format is the same. If you already have 0.3.1, you do not need to update.

- **Development only** – the source code of the user interface is now type checked with TypeScript 7.1. The built interface is identical to the one in 0.3.1.

Coming from 0.3.0 or older? See what is new in [0.3.1](https://github.com/TimUx/opencrate/releases/tag/v0.3.1) and [0.3.0](https://github.com/TimUx/opencrate/releases/tag/v0.3.0). When you update from 0.2 or older, the database is upgraded automatically on first start (a backup is made first).

> **Still not tested on real hardware:** GPU analysis through DirectX 12 (Windows) and Metal (macOS) has only been built with wgpu 31, not run on a graphics card. If you see problems, please open an [issue](https://github.com/TimUx/opencrate/issues).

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

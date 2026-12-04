Free DJ library manager: import from Mixxx, Traktor, Rekordbox XML and M3U, manage playlists, hot cues, loops and beat grids, analyse BPM/key, and export to Traktor, Rekordbox XML, M3U8, Mixxx, Serato DJ, Engine DJ or a CDJ/XDJ USB stick – including the music files.

> **Early release (0.x).** The export formats are covered by tests, but most have not yet been checked on real players or in the target programs. Please report problems as [issues](https://github.com/TimUx/opencrate/issues).

## New in 0.2.0

- **Import a music folder** – no DJ program needed: audio files (MP3, FLAC, WAV, AIFF, M4A/AAC/ALAC, OGG) with their tags, BPM and key; the folder structure can become crates. Then analyse, set cues and export. CLI: `opencrate import folder <dir>`.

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

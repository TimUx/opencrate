Free DJ library manager: import from Mixxx, Traktor, Rekordbox and M3U, manage playlists and hot cues, analyse BPM/key, and export for Traktor, Rekordbox or M3U – including a USB stick with the music files.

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

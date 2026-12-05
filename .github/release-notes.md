Free DJ library manager: import from Mixxx, Traktor, Rekordbox XML and M3U, manage playlists, hot cues, loops and beat grids, analyse BPM/key, and export to Traktor, Rekordbox XML, M3U8, Mixxx, Serato DJ, Engine DJ or a CDJ/XDJ USB stick – including the music files.

> **Early release (0.x).** The export formats are covered by tests, but most have not yet been checked on real players or in the target programs. Please report problems as [issues](https://github.com/TimUx/opencrate/issues).

## New in 0.3.0

**Preparing a set**
- **Smart playlists** – rules (genre, BPM, key, rating, year, length, date added, colour, energy, other lists, analysed) with live count, sort order and limit. They update themselves and export like normal playlists.
- **Energy 1–10** per track, estimated from the analysis (a rule of thumb – adjust it by hand). Column, editors, smart rules; CLI `opencrate energy`.
- **Set planner** – *Next track* suggests what fits after the loaded track by key (Camelot), tempo and the energy direction you want (↗ ↔ ↘). CLI `opencrate next`.
- **Auto cues** at intro, drops, breakdowns and outro.

**Library tools**
- **Complete tags online** from MusicBrainz and AcoustID (enter your own free AcoustID key in the settings), **covers** from the Cover Art Archive.
- **Duplicates** – find and merge; **relocate** missing files; **quality check** for transcodes, clipping and broken files.
- **Edit several tracks at once**, **watch folders** for new music, **export profiles**.
- **Write tags into the audio files** – only on request, never automatically.
- **Automatic backups** of the library with restore.
- **Gig cues** – take cues and loops you set on the player back from a played rekordbox USB stick or Engine DJ drive.

The database is upgraded automatically on first start (a backup is made first).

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

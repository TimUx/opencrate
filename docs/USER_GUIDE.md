# OpenCrate – User Guide

OpenCrate manages your DJ library. You bring in tracks, playlists, crates, hot cues, loops and beat
grids from one DJ program, edit them and hand them on to another. The typical case:
1. Prepare sets in **Mixxx**.
2. Write them to a USB stick.
3. Import them into **Traktor Pro 4** on a friend's computer.

The same library can also go onto a stick for CDJ/XDJ players, Engine DJ players or Serato.

> The screenshots show the app's demo mode with a made-up library. To retake them, run
> [`scripts/screenshots.mjs`](../scripts/screenshots.mjs). This guide is also available
> [in German](HANDBUCH.md).

**Contents**

1. [Principles: what OpenCrate does with your files](#1-principles)
2. [Installation and start](#2-installation-and-start)
3. [The window](#3-the-window)
4. [Importing a library or a music folder](#4-importing-a-library)
5. [Finding tracks: search, filters, columns](#5-finding-tracks)
6. [Playlists, crates and folders](#6-playlists-crates-and-folders)
7. [Track panel: playback, cues, loops, beat grid](#7-track-panel)
8. [Metadata, covers and completing tags online](#8-metadata-and-covers)
9. [Analysis: BPM, beat grid, key, waveform](#9-analysis)
10. [Tools: missing files, duplicates, auto cues, quality, backups](#10-tools)
11. [Undo and redo](#11-undo-and-redo)
12. [Exporting to other DJ programs and players](#12-export)
13. [Settings and keyboard shortcuts](#13-settings-and-keyboard-shortcuts)
14. [Command line](#14-command-line)
15. [Troubleshooting](#15-troubleshooting)

---

## 1. Principles

- **Other programs' libraries stay untouched.** On import OpenCrate only reads:
  - The Mixxx database is read from a temporary copy.
  - Traktor NML and Rekordbox XML are read directly, but never written.
- **Audio files stay unchanged.** Two exceptions, both only on explicit request:
  - The Serato export writes cues only into the copies on the stick by default, into your originals
    only if you switch that on.
  - **Write tags into the files** (right-click on tracks) writes title, artist, album, genre,
    comment, year, track number, BPM and key into the selected files – only after a confirmation
    that shows what changes.
- **Exports only overwrite OpenCrate's own exports.**
  - OpenCrate never touches a rekordbox, Engine or Serato folder that it did not create itself.
  - An earlier OpenCrate export is replaced. When audio files are copied, only new and changed files
    are copied.
- **Own library:** Everything you do in OpenCrate is stored in its own database:

  | System | Path |
  |---|---|
  | Linux | `~/.local/share/OpenCrate/library.sqlite` |
  | macOS | `~/Library/Application Support/OpenCrate/library.sqlite` |
  | Windows | `%APPDATA%\OpenCrate\library.sqlite` |

  OpenCrate backs it up by itself (see [Backups](#backups)); to copy it by hand, close OpenCrate
  first. To use another library (e.g. a test
  library), set the environment variable `OPENCRATE_LIBRARY`.

## 2. Installation and start

- **Ready-made packages:** Every version gets installers on the
  [releases page](https://github.com/TimUx/opencrate/releases):

  | System | Package |
  |---|---|
  | Windows | `.exe` or `.msi` |
  | macOS | `.dmg`, runs on Intel and Apple Silicon |
  | Linux | AppImage or `.deb` |

  Each also comes with the command-line program `opencrate`.
- **First start:** The packages are not signed yet, so confirm the first start once:
  - Windows: "More info → Run anyway".
  - macOS: right-click the app → "Open".
- **From source** (developers):
  - `./dev.sh cargo tauri dev` starts the app in the Docker dev container.
  - `./dev.sh bash -c "cd ui && npm run dev"` starts only the interface with demo data at
    http://localhost:1420.

## 3. The window

![Main window with a loaded track](images/en/01-overview.png)

| Area | Contents |
|---|---|
| **Left: sidebar** | The whole **Collection**, below it the tree of folders, playlists and crates. At the bottom the views Import, Export, Analyse and Settings, and the language (DE/EN). |
| **Centre: track table** | The tracks of the selected list, with search and filters above. |
| **Bottom: track panel** | The track you clicked: waveform, playback, 8 hot-cue pads, cue list, beat grid tools. |
| **Right: metadata** | Opens with **Ctrl + I** or "Metadata" at the bottom right. |
| **Status bar** | Numbers of tracks, analysed tracks, hot cues and lists; missing files; the arrows **↶ ↷** for undo/redo; the hardware used for analysis. |

## 4. Importing a library

![Import from Mixxx with preview](images/en/07-import.png)

1. Choose **Import** in the sidebar.
2. Pick the source:

   | Source | File |
   |---|---|
   | **Music folder** | A folder of audio files, no DJ program needed (see below). |
   | **Mixxx** | `mixxxdb.sqlite`. OpenCrate fills in the default path itself. Quit Mixxx first, so all its changes are saved. |
   | **Traktor** | `collection.nml` from the Traktor folder, or an exported playlist NML. |
   | **Rekordbox XML** | In rekordbox: File → "Export Collection in xml format". |
   | **M3U / M3U8** | A playlist file. |

3. **Read file** shows a preview without changing anything:
   - how many tracks, lists and hot cues were found;
   - how many files are missing;
   - warnings, e.g. about unknown values.
4. Options:
   - **Put lists into folder:** the imported playlists go into a folder of their own, e.g. "Mixxx".
   - **Replace cues and grids:** for tracks already in the collection, cues and beat grid are
     replaced by the imported ones. Otherwise the existing values stay.
5. **Import** applies everything in one step.

**Importing again** is safe:
- Tracks are recognised by their origin and file path and updated, not duplicated.
- Lists with the same name are updated.
- Tracks with a **BPM lock** keep their beat grid.

### Importing a music folder

Without a DJ program you can start straight from your audio files:

![Importing a music folder with preview](images/en/07-folder.png)

1. Under **Import** choose the **Music folder** card and pick the folder with **Browse …**.
   Sub-folders are read too; hidden folders (`.name`) are not.
2. MP3, FLAC, WAV, AIFF, M4A/AAC/ALAC and OGG are read. Title, artist, album, genre, comment, year,
   track number, BPM and key come from the tags. Without a title tag OpenCrate uses the file name and
   splits "Artist - Title.mp3".
3. **Lists** decides what the folders become:

   | Option | Result |
   |---|---|
   | **Crate per folder** | Keeps the folder structure: every folder with music becomes a crate, folders with sub-folders become folders. |
   | **One crate** | One crate named after the folder, with all tracks. |
   | **Tracks only** | The tracks only go into the collection. |

4. **Read folder** shows the preview, **Import** applies it.
5. Then **Analyse new tracks** takes you to the [analysis](#9-analysis): BPM, beat grid, key and
   waveform. After that set cues in the [track panel](#7-track-panel), build playlists and
   [export](#12-export).

OpenCrate does not change the audio files. When you add music to the folder, simply import it again:
known tracks are recognised, only new ones are added, and the crates follow the folder's content.

## 5. Finding tracks

Above the table:

| Tool | Function |
|---|---|
| **Search** (Ctrl + F) | Searches title, artist, album, genre, comment and file path. With several words, all must match. |
| **BPM min / max** | Tempo range. |
| **Key** | Only tracks in this key. With **Harmonic**, also the compatible neighbours (± 1 on the circle of fifths, relative major/minor). |
| **Matching** | Sets the filters to the loaded track: harmonically compatible keys, BPM ± 6 %. |
| **Clear filters** | Appears as soon as a filter is active. |

**Sorting:**
- Clicking a column header sorts by it, a second click reverses the order, a third click removes
  the sorting.
- In a playlist, **#** is the position in the playlist.

**Selecting:**

| Input | Effect |
|---|---|
| Click | Selects a track and loads it into the panel |
| Shift-click | Selects a range |
| Ctrl-click | Adds single tracks |
| Ctrl + A | Selects all |
| ↑ / ↓ | Moves to the previous / next track |
| Enter or double-click | Plays the track |

**Right-clicking** tracks opens a menu with these entries:
- Play, Edit metadata;
- Analyse, Re-analyse;
- Add to a list, Remove from this list;
- Remove from collection. The audio file is kept.

### Columns

![Column menu of the table](images/en/04-columns.png)

- **Show and hide:** right-click the headers. The choices are #, Cover, Colour, Title, Artist,
  Album, Genre, BPM, Key, Length, Rating, Year, Added and Status.
- **Change width:** drag the right edge of a header. Double-clicking the edge resets that column;
  "Reset column widths" in the right-click menu resets all of them.
- **Wide table:** if it is wider than the window, it scrolls sideways.
- **Saving:** the column selection and widths are remembered.
- **Rating:** clicking a star sets it; clicking the same star again clears it.
- **Status:**

  | Symbol | Meaning |
  |---|---|
  | ● | Analysed |
  | ○ | Not analysed yet |
  | ⚠ | File not found |

## 6. Playlists, crates and folders

![Playlist with the tree's context menu](images/en/05-playlists.png)

**The three kinds:**

| Kind | Properties |
|---|---|
| **Playlist** (≡) | Fixed order; a track may appear several times. For sets. |
| **Crate** (▣) | Each track only once, no order. For sorting by style, mood and so on. |
| **Folder** (▸) | Holds playlists, crates and further folders. Clicking it shows all tracks of the lists inside. |

**How to:**

| Action | How |
|---|---|
| Create | **＋** next to "Playlists & Crates", or right-click → New playlist / New crate / New folder. In a folder's context menu, the new list is created inside it. |
| Rename | Double-click, **F2** or right-click → Rename |
| Move | Drag and drop lists and folders in the tree |
| Add tracks | Drag tracks from the table onto a list in the tree, or right-click → "Add to …" |
| Change the order | Drag rows within a playlist; this works only while the table is not sorted |
| Remove tracks | Select them and press **Delete**. They stay in the collection. |
| Delete | Right-click → Delete. Deletes the list with everything inside; the tracks stay in the collection. Can be undone. |
| Export | Right-click → Export … opens the export with this list |

### Smart playlists

![Rules of a smart playlist](images/en/15-smart-playlist.png)

A smart playlist (✦) fills itself by rules, e.g. "genre contains House, BPM 120–126, at least three
stars". Right-click in the tree → **New smart playlist …**

- **Rules:** text (genre, artist, title, album, comment, file path: contains / does not contain /
  is / is not), BPM, key (one or more), rating, year, length, added in the last N days, colour, in
  another list (or not), analysed yes/no.
- **All rules** or **at least one rule** must match. Without rules, all tracks match.
- **Sort** by artist, title, BPM, key (Camelot order), rating, year, date added or length; **at
  most** limits the number.
- The bottom of the dialog shows how many tracks match right now.

The list updates after every change to the library, after imports and analyses, and at start-up.
Tracks cannot be added or removed by hand. An export writes it as a normal playlist with the tracks
of that moment. **Turn into a normal playlist** keeps the current tracks and makes them editable
again.

### Energy and set planner

![Set planner: fitting next tracks with the energy column](images/en/16-set-planner.png)

**Energy** (column "Energy") is a number from 1 (calm) to 10 (peak time).
- The analysis estimates it from the waveform and the tempo: loudness of the main parts, how much of
  the track has full bass, brightness and BPM. It is a rule of thumb, not a verdict – change the
  number in the metadata editor if it is off.
- Your own values are kept by a normal analysis. Right-click → **Estimate energy** estimates again
  and overwrites.
- Energy is also a rule and sort order in smart playlists.

The **set planner** suggests what fits after the loaded track:
1. Load a track and click **Next track** in the toolbar.
2. The table shows the best 50 suggestions, best first. They are rated by key (same, ±1 on the
   Camelot wheel or relative fit best), tempo (at most 8 % apart; half and double tempo count) and
   the energy you want: **↗** raise, **↔** hold, **↘** lower.
3. When you load a suggestion, the planner plans the next step right away. The previous track
   counts as played and is not suggested again.
4. If a playlist is open when you start, its tracks count as played. That is how you fill a set:
   drag a suggestion onto the playlist, load it, go on.

**Close planner** shows the list again.

## 7. Track panel

![Track panel](images/en/02-track-panel.png)

**Header:**
- Play button (space bar) and cover.
- Title and artist.
- Position and length, BPM and key.
- If the panel shows **"no audio"**, the file cannot be played here, e.g. because it is missing.
  Cues and grid can still be edited.

**Waveform:**
- At the top, the detail view with the beat grid. Long lines are bar starts (downbeats), coloured
  lines are cues.
  - Dragging scrubs.
  - The mouse wheel zooms.
- Below, the overview of the whole track; a click jumps there.
- The colours show bass, mids and highs.

**Hot cues (pads A–H):**
- Clicking an **empty pad** (or key **1–8**) sets a hot cue at the playhead.
- Clicking a **set pad** jumps there and plays.
- **Right-clicking** a pad: rename, move to the current position, choose a colour, delete.
- **Shift + 1–8** deletes a hot cue.

**More cues** (row below the pads):

| Button | Effect |
|---|---|
| **Load cue** | The track starts here when loaded. |
| **+ Memory** (key **M**) | A marker without a pad. |
| **Length + Loop** | A saved loop of 1–32 beats from the playhead. |
| **Snap to beat** | New cues land on the nearest beat of the grid. |

On the right, all cues are listed:
- Clicking the time jumps there.
- Double-clicking the name renames the cue.
- **×** deletes it.

**Beat grid** (bottom row):

| Button | Effect |
|---|---|
| 🔓 / 🔒 | **BPM lock**. Neither analysis nor an import changes a locked track; the grid buttons are disabled. |
| BPM field, **½**, **×2** | Set, halve or double the tempo |
| **« ‹ › »** | Shift the grid by −10 / −1 / +1 / +10 ms |
| **1 here** | Puts the first beat of a bar at the playhead (fixes the downbeat) |
| **TAP** | Click along with the beat. After four clicks the tapped tempo and "Use" appear. |

Several grid clicks in quick succession count as one undo step.

## 8. Metadata and covers

![Metadata editor with cover](images/en/03-metadata.png)

**Opening:** Ctrl + I, "Metadata" in the status bar, or right-click → "Edit metadata".

**Editing:**
- Fields: title, artist, album, genre, year, track number, BPM, key, BPM lock, rating, colour and
  comment.
- Saving: every change is saved as soon as you leave the field.
- What it does not touch:
  - The audio file stays unchanged.
  - The values reach other programs only through an export.

Below the fields are the file path, length, format and the date of analysis.

**Several tracks at once:** when you select several tracks (Ctrl- or Shift-click), the editor shows
artist, album, genre, year, rating, colour and comment. Fields where the tracks differ read
"(mixed)". A change applies to all selected tracks and is undone in one step. The genre field
suggests the genres already in the library.

**Covers:**
- **Source:** OpenCrate shows the cover embedded in the track. If there is none, it uses an image in
  the same folder (`cover.jpg`, `folder.jpg`, `front.jpg`, `album.jpg`, also `.png`).
- **Where shown:** in the track panel, in the metadata editor and in the table's "Cover" column.
- **On export:** the CDJ stick gets the covers automatically.
- **Storage:** covers are only read, never stored in the library.
- **Downloading missing covers:** under **Complete tags → Missing covers**, OpenCrate fetches the
  album cover from the [Cover Art Archive](https://coverartarchive.org) for tracks without one. The
  track is looked up on MusicBrainz as for the tags; a cover is used only for a sure match (90 % or
  more). The images are kept in the `covers` folder next to the library; audio files and music
  folders stay unchanged. Embedded covers and images in the folder always come first.

### Completing tags online

![Suggestions from MusicBrainz with a choice per field](images/en/11-tags.png)

OpenCrate fetches missing details from [MusicBrainz](https://musicbrainz.org), the free music
database. Tracks without usable tags (e.g. "track01.mp3") are recognised by their sound through
[AcoustID](https://acoustid.org).

1. Choose **Complete tags** in the sidebar, or **Complete tags online** in the table's context
   menu.
2. Pick the tracks: **Incomplete** (no artist, album, genre or year), **All**, the current list or
   the selection.
3. **Look up** queries the services. MusicBrainz allows one request per second, so 100 tracks take
   a few minutes. **Cancel** works at any time.
4. For every track found, OpenCrate shows the changes field by field: old value → new value.
   - Only **empty fields** are preselected – plus title/artist when they were only taken from the
     file name and the track was recognised by its sound.
   - With several matches, pick the right one in the drop-down. Original releases come before
     compilations and DJ mixes.
   - For **uncertain matches** (below 80 %) nothing is preselected.
5. **Apply changes** stores the ticked values in one step; **Ctrl+Z** reverts all of them.

Good to know:
- The values go **only into the OpenCrate library**, not into the audio files. Exports carry them
  to the target programs.
- The lookup sends artist and title, or an acoustic fingerprint, to MusicBrainz and AcoustID –
  nothing else.
- BPM and key still come from OpenCrate's own [analysis](#9-analysis).
- Promos, white labels and edits are often missing from MusicBrainz and are then not found.
- **AcoustID key:** recognising tracks by their sound needs your own free key. Sign in once at
  [acoustid.org/new-application](https://acoustid.org/new-application), register an application
  (e.g. "OpenCrate") and enter the key shown under **Settings → AcoustID key**. Without a key
  OpenCrate only finds tracks whose artist and title are known. On the command line: `--acoustid-key`
  or the `OPENCRATE_ACOUSTID_KEY` environment variable.

## 9. Analysis

![Analysis view](images/en/09-analysis.png)

**What the analysis finds:**
- The tempo (BPM) and the beat grid with its first beat.
- The key.
- A three-band waveform.

**Choosing tracks:**
- **Not analysed yet.**
- **All** tracks.
- The **current list**.
- Exactly the selected tracks, via the table's right-click menu.

**Existing values:**
- Without **"Overwrite existing BPM, grid and key"**, values that are already set stay, e.g. those
  from Mixxx.
- Locked tracks are never changed.

**Related settings:**
- Set the tempo range in the settings (default 85–175 BPM). For drum & bass, 120–180 works well, for
  example.
- The analysis runs on all processor cores and can be cancelled.
- After an analysis, earlier edits can no longer be undone.

## 10. Tools

**Tools** in the sidebar holds clean-up functions for the library. Every change made there can be
undone with **Ctrl+Z**.

### Finding missing files

When the status bar says **"… files missing"**, clicking it opens this tab.

1. **Check all files** looks which files are still in place.
2. Choose the folder where the music lives now and click **Search for missing files**.
3. OpenCrate proposes a new path for every track it finds. It matches by the same name and size, the
   same name, the same size, or artist and title in the file name with the same length. The last two
   are marked grey: check them briefly.
4. If a proposal is wrong, pick one of the alternatives from the list or untick it.
5. **Apply … paths** changes only the paths. Cues, beat grids and lists stay with the track.

### Merging duplicates

![Duplicates found, with the track to keep selected](images/en/12-duplicates.png)

**Find duplicates** finds songs that are in the library twice:
- the same artist, title and length (at most two seconds apart). Case and punctuation do not count.
  Different mixes of a song have different lengths and stay apart.
- the same file in two folders (same name, same size).

Each group preselects the track with the most work in it: file present, most cues, analysed, best
rating, highest bitrate. Use the circle in front of another track to keep that one instead.

**Merge** keeps that track and removes the others from the library:
- Playlists and crates point to the kept track afterwards.
- Empty fields (album, genre, year, key, colour …) are filled from the copies; the best rating wins.
- If the kept track has no cues, it takes those of the copy with the most cues. Beat grid and
  waveform come from an analysed copy of the same length.
- The origin in other programs moves along, so a new import does not add the copy again.
- The audio files themselves stay on disk.

### Bring gig cues back

![New cues from a played stick](images/en/14-gig-cues.png)

At a gig you often set or move cues right on the player. Those cues then exist only on the stick.
**Gig cues** brings them back into the library.

1. Plug in the played stick and click **Choose stick …**. Choose the top folder of the stick.
   OpenCrate reads rekordbox exports for CDJ/XDJ (`PIONEER/`) and Engine DJ drives
   (`Engine Library/`), whichever program wrote them.
2. OpenCrate looks for each track of the stick in the library: by file name first, else by artist
   and title. The length must agree within three seconds. Matches by title are marked: check them.
3. The list shows the new cues (**+**) and the cues that are replaced (**−**, struck through) per
   track.
4. **Take … cues** stores them for the ticked tracks.

What happens:
- Cues that are already at the same position in the library stay as they are.
- Where a pad on the stick holds a different cue than in the library, the stick's cue wins. If the
  player gave it no name or colour, the old cue's name and colour are kept.
- Cues missing on the stick stay in the library. Nothing is deleted.
- The stick is only read, never changed. OpenCrate backs up the library first.

### Auto cues

Right-click tracks → **Set auto cues** places hot cues where the track changes:

| Cue | Colour | Position |
| --- | --- | --- |
| Intro | green | first downbeat |
| Drop, Drop 2 … | red | the bass comes in |
| Breakdown | blue | the bass pauses for at least eight bars |
| Outro | yellow | the bass stops for good; otherwise 16 bars before the end |

- They are based on the beat grid and waveform from the analysis. Tracks not analysed yet are
  skipped.
- Only free pads are used. If one of your own hot cues lies within half a second, the automatic one
  is left out.
- **Set auto cues, replacing own hot cues** first removes the track's own hot cues.
- In the analysis view, **"Then set auto cues"** places them right after the analysis.

### Checking quality

![Result of the quality check](images/en/13-quality.png)

**Check all tracks** (or **Check selected**) decodes every file completely and reports:

| Message | Meaning |
| --- | --- |
| probably upconverted | The file is FLAC/WAV or has 256 kbit/s or more, but everything above a frequency edge is missing – typical of a 128 kbit/s MP3 (edge around 16 kHz) that was saved again |
| clipping | at least 30 spots per minute where the signal hits the limit |
| truncated | the file is more than three seconds shorter than its header says |
| broken blocks / reading stops early | parts of the file cannot be decoded |
| unreadable | the file cannot be opened at all |

The check takes about as long as an analysis and changes nothing. **Create crate** puts the tracks
with issues into a new crate, so you can go through them at your own pace. Old recordings without
highs look like upconverted files; if in doubt, check with a spectrogram.

### Writing tags into the files

The metadata you edit in OpenCrate is first stored in the library only. To let other programs
(players, music managers, a DJ program without import) see the values, select the tracks and choose
**Write tags into the files** from the right-click menu.

- The confirmation shows how many files change and which fields.
- Only fields that are set in the library and differ from the file are written. An empty field
  leaves the file unchanged.
- Everything else in the tag is kept, e.g. cover art and other programs' cue data. An ID3v2.3 tag
  stays ID3v2.3. The key is written in classic notation (`Am`, `F#`).
- Supported: MP3, AIFF, WAV, FLAC, M4A/AAC/ALAC.
- The library is backed up first, **the audio files are not**. This cannot be undone with Ctrl+Z.

### Backups

OpenCrate backs up the library by itself:
- once a day at start-up,
- before a new OpenCrate version upgrades the library (the old version can still open that
  backup),
- before every import,
- before merging duplicates,
- before an analysis with **"Overwrite existing BPM, grid and key"**.

The ten newest automatic backups are kept; older ones are deleted. **Back up now** makes your own
backup, which stays until you delete it.

**Restore** resets the whole library to the state of the backup. The current state is backed up
first, so you can go back. The backups are in the `backups` folder next to the library. They hold
the library only, not your audio files.

## 11. Undo and redo

![Status bar with an undo message](images/en/06-undo.png)

**What can be undone:**
- Metadata and rating.
- Cues and loops, beat grid and BPM.
- Creating, renaming, moving and deleting lists and folders.
- Adding and removing tracks.
- Removing tracks from the collection, including their cues, grids and list entries.

**How:**

| Action | Input |
|---|---|
| Undo | **Ctrl + Z** or **↶** in the status bar |
| Redo | **Ctrl + Shift + Z**, **Ctrl + Y** or **↷** |

Hovering over the arrows shows what would be reverted. A message confirms each step.

**Good to know:**
- The last 100 steps are kept until the app is closed.
- In text fields, Ctrl + Z works on the text as usual.
- **Import and analysis cannot be undone.** After them, the history starts afresh.

## 12. Export

![Export for Traktor to a USB stick](images/en/08-export.png)

**Profiles:** save an export you need often under a name at the top (e.g. "Stick for Traktor at
Max") with **Save as profile**. It stores the format, target folder, system, drive, lists and all
other settings. Clicking the name loads them, **▶** loads and exports right away, **✕** deletes the
profile.

1. **Choose the format:**

   | Format | For | What is written |
   |---|---|---|
   | **Traktor** | Traktor Pro 4 | `OpenCrate/traktor.nml` |
   | **Rekordbox XML** | rekordbox 6/7 | `OpenCrate/rekordbox.xml` |
   | **M3U8** | almost any program | one playlist file per list |
   | **Mixxx** | Mixxx | its own Mixxx profile with a new database |
   | **Rekordbox USB (CDJ)** | Pioneer/AlphaTheta CDJ/XDJ | `PIONEER/` and `Contents/`; the player reads the stick directly |
   | **Serato DJ** | Serato DJ | `_Serato_/` with crates; cues and grid in the audio files |
   | **Engine DJ** | Denon/Numark players, Engine DJ Desktop | `Engine Library/Database2/m.db` |

2. **What:** the whole collection or selected lists and folders.
   - Optionally, everything goes into one folder in the target program.
3. **Where:** the destination folder on this computer, e.g. the mounted USB stick.
   - For Traktor, Rekordbox XML and M3U8, also the system of the **target computer**: on Windows
     its drive letter (e.g. `E:`), on macOS the stick's name. The file then contains the paths under
     which the target program finds the music.
   - For CDJ, Serato and Engine, the **root of the stick**. For Engine also the Engine version of
     the players, because older firmware cannot read newer databases.
4. Options:

   | Option | Effect |
   |---|---|
   | **Copy audio files to the stick** | Puts the music under `Music/` on the stick: by artist, by playlist or flat. The next export copies only new and changed files. |
   | **Analysis lock** (Traktor) / **Lock the beatgrid** (Serato, Engine) | The target program keeps the beat grid and BPM instead of re-analysing. |
   | **MP3 cue offset** | Only needed if the target program shows all MP3 cues shifted by the same amount. |
   | **Write into the original files** (Serato only, without copying) | Writes cues into your original files. Use with care. |

5. **Check:** the preview lists tracks, lists, hot cues, the files to copy and warnings, e.g.
   missing files or paths that cannot be converted.
6. **Export.**

Afterwards the destination holds `OpenCrate/README.txt`, with import instructions for the target
program.

**Traktor on another computer:**
1. Plug in the stick.
2. In Traktor: File → "Import Another Collection" → `E:\OpenCrate\traktor.nml`.

Several formats fit on the same stick. Export Serato last: a later export that copies files
replaces the copies, and with them the Serato data inside. The checklist for real players is in
[HARDWARE_TEST.md](HARDWARE_TEST.md) (German); details on every format are in
[FORMATS.md](FORMATS.md).

## 13. Settings and keyboard shortcuts

![Settings](images/en/10-settings.png)

| Setting | Choices |
|---|---|
| **Language** | German or English |
| **Key notation** | Camelot (8A), Open Key (1m) or classic (Am) |
| **Tempo range** for analysis | Default 85–175 BPM |
| **Compute backend** | Automatic, CPU or GPU. Both give the same results; Automatic picks the faster one. |
| **AcoustID key** | Your own key for recognising tracks by their sound (see [Completing tags online](#completing-tags-online)) |
| **Watch folders** | Music folders whose new files OpenCrate imports at start-up and every 15 minutes while it runs. As with the music folder import, choose "Crate per folder", "One crate" or "Tracks only"; existing crates grow with the folder. A drive that is not connected is skipped. **Check now** looks right away. |

| Key | Function |
|---|---|
| Space | Play / pause |
| 1 – 8 | Set or jump to hot cue A–H |
| Shift + 1 – 8 | Delete hot cue |
| M | Set memory cue |
| ← / → | Jump 4 beats (with Shift: 16) |
| ↑ / ↓ | Previous / next track |
| Enter | Play the selected track |
| Ctrl + F | Search |
| Ctrl + I | Metadata editor |
| Ctrl + Z | Undo |
| Ctrl + Shift + Z, Ctrl + Y | Redo |
| Delete | Remove from the list |
| F2 | Rename list |

On the Mac, use ⌘ instead of Ctrl.

## 14. Command line

The program `opencrate` does the same without the interface, e.g. for scripts. It uses the same
library as the app.

```bash
opencrate info                                   # library overview
opencrate import mixxx --dry-run                 # preview of the Mixxx import
opencrate import mixxx
opencrate import folder ~/Music/New              # music folder, one crate per folder
opencrate import folder ~/Music/New --lists single   # … or one crate (none: tracks only)
opencrate analyze --library-tracks               # analyse new tracks
opencrate tags                                   # suggestions for incomplete tracks
opencrate tags --apply                           # … store sure matches (≥ 90 %)
opencrate relocate ~/Music --apply               # find missing files again
opencrate duplicates                             # list duplicates; --merge merges them
opencrate gig-cues /media/STICK                  # cues from a played stick; --apply takes them
opencrate energy                                 # estimate the energy (1–10) of analysed tracks
opencrate next 42 --energy up                    # what fits after track 42, with more energy
opencrate auto-cues                              # auto cues for all analysed tracks
opencrate backup                                 # make a backup; --restore <file> restores one
opencrate quality                                # check the quality of all tracks; --file <file>
opencrate covers                                 # download missing covers from the Cover Art Archive
opencrate write-tags 12 13                       # show what would change in the files; --apply writes
opencrate watch ~/Music/New                      # import new files (e.g. from cron)
opencrate export traktor --out /media/me/STICK --target-os windows --volume E: \
    --copy-files --playlist "Friday Set"
opencrate export rekordbox-usb --out /media/me/STICK --copy-files --playlist "Friday Set"
opencrate export engine-dj --engine-schema list  # selectable Engine versions
```

`opencrate <command> --help` lists all options.

## 15. Troubleshooting

| Problem | Solution |
|---|---|
| The Mixxx import shows old data | Quit Mixxx and import again. Mixxx saves some changes only when it quits. |
| Tracks marked ⚠ / "files missing" | The file is no longer at the stored location. Import again from the program that knows the new location. Exports report missing files and skip them. |
| Traktor shows files as "Missing" | The drive letter in the export does not match the stick's letter on the Traktor computer. Export again with the right letter; copied files are not copied a second time. |
| All MP3 cues are shifted by the same amount | Estimate the shift in ms and enter it as **MP3 cue offset** when exporting. |
| The analysis does not change a track | The track has a BPM lock (🔒), or values exist and "Overwrite" is off. |
| The export refuses the destination | It contains a rekordbox, Serato or Engine folder that OpenCrate did not create. Use another or an empty stick. |
| "no audio" in the track panel | The file is missing, or the system cannot play the format (on Linux, GStreamer plugins are then missing). Editing still works. |

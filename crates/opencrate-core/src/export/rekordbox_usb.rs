// SPDX-License-Identifier: GPL-3.0-or-later
//! Rekordbox device export for Pioneer/AlphaTheta players (CDJ/XDJ): `PIONEER/rekordbox/export.pdb`
//! (written with rekordcrate) plus `PIONEER/USBANLZ/…/ANLZ0000.DAT/.EXT` per track (beat grid,
//! cues, waveforms; see `anlz.rs`). Audio files live under `/Contents/` on the stick.
//!
//! OpenCrate never touches an export it did not write: if `PIONEER/rekordbox` exists without
//! OpenCrate's marker file, the export is refused.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rekordcrate::device::layout::anlz_folder;
use rekordcrate::util::{ColorIndex, FileType, Rating};
use rekordcrate::{DeviceExport, PlaylistTreeNodeId, TrackId as PdbTrackId};

use super::ExportSet;
use super::anlz::{self, AnlzInput, LABEL_COLORS, nearest};
use crate::analysis::{self, decode};
use crate::db::Library;
use crate::import::util::civil_from_days;
use crate::import::{ImportedNode, Warning, WarningKind};
use crate::key::KeyNotation;
use crate::model::{NodeKind, Waveform};
use crate::{Error, Result};

/// Folder on the stick that holds the audio files (rekordbox convention).
pub const CONTENTS_DIR: &str = "Contents";
/// Written next to `export.pdb`; allows OpenCrate to replace its own earlier export.
pub const MARKER: &str = "PIONEER/rekordbox/OPENCRATE.txt";

fn rb(e: rekordcrate::Error) -> Error {
    Error::Invalid(format!("rekordbox export: {e}"))
}

/// Refuses to overwrite a rekordbox export that OpenCrate did not create.
pub fn check_target(root: &Path) -> Result<()> {
    if root.join("PIONEER/rekordbox").exists() && !root.join(MARKER).exists() {
        return Err(Error::Invalid(format!(
            "{} already contains a rekordbox export (PIONEER/rekordbox) that was not written by \
             OpenCrate – use an empty stick or remove the PIONEER folder yourself",
            root.display()
        )));
    }
    Ok(())
}

fn file_type(path: &str) -> FileType {
    match path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp3") => FileType::Mp3,
        Some("m4a" | "mp4" | "aac") => FileType::M4a,
        Some("flac") => FileType::Flac,
        Some("wav") => FileType::Wav,
        Some("aif" | "aiff") => FileType::Aiff,
        _ => FileType::Unknown,
    }
}

fn color_index(rgb: Option<u32>) -> ColorIndex {
    match rgb.map(|c| nearest(&LABEL_COLORS, c)) {
        Some(1) => ColorIndex::Pink,
        Some(2) => ColorIndex::Red,
        Some(3) => ColorIndex::Orange,
        Some(4) => ColorIndex::Yellow,
        Some(5) => ColorIndex::Green,
        Some(6) => ColorIndex::Aqua,
        Some(7) => ColorIndex::Blue,
        Some(8) => ColorIndex::Purple,
        _ => ColorIndex::None,
    }
}

fn rating(stars: u8) -> Rating {
    match stars {
        1 => Rating::One,
        2 => Rating::Two,
        3 => Rating::Three,
        4 => Rating::Four,
        5.. => Rating::Five,
        0 => Rating::Zero,
    }
}

fn date(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Writes the export to the device root `root`. Waveforms come from the library; tracks that
/// have none are analysed on the fly (if the file is readable).
pub fn write(
    set: &ExportSet,
    lib: Option<&Library>,
    root: &Path,
    now: i64,
) -> Result<Vec<Warning>> {
    check_target(root)?;
    // Start from a clean state: remove OpenCrate's previous export (never a foreign one).
    if root.join(MARKER).exists() {
        fs::remove_dir_all(root.join("PIONEER/rekordbox"))?;
        let _ = fs::remove_dir_all(root.join("PIONEER/USBANLZ"));
    }
    let mut warnings = Vec::new();
    let mut export = DeviceExport::create(root).map_err(rb)?;
    let mut ids: Vec<PdbTrackId> = Vec::with_capacity(set.tracks.len());
    let mut covers = Covers::new()?;

    for et in &set.tracks {
        let t = &et.track;
        let device_path = et.target.slashed();
        let local = Path::new(&t.path);
        let probe = decode::probe(local).ok();
        let duration = t
            .duration_sec
            .or(probe.and_then(|p| p.duration_sec))
            .unwrap_or(0.0);
        let sample_rate = t
            .samplerate
            .or(probe.map(|p| p.sample_rate))
            .unwrap_or(44_100);
        let file_size = t
            .file_size
            .or_else(|| fs::metadata(local).ok().map(|m| m.len()))
            .unwrap_or(0);

        let track = rekordcrate::Track {
            title: if t.title.is_empty() {
                t.file_name().to_string()
            } else {
                t.title.clone()
            },
            artist: t.artist.clone(),
            album: t.album.clone(),
            genre: t.genre.clone(),
            key: t
                .key
                .map(|k| k.format(KeyNotation::Classic))
                .unwrap_or_default(),
            comment: t.comment.clone(),
            date_added: date(if t.date_added > 0 { t.date_added } else { now }),
            release_date: String::new(),
            file_path: device_path.clone(),
            filename: et.target.file.clone(),
            tempo: t
                .bpm
                .or(et.beat_markers.first().map(|m| m.bpm))
                .unwrap_or(0.0) as f32,
            bitrate: t.bitrate.unwrap_or(0),
            sample_rate,
            sample_depth: 16,
            duration_secs: duration.round().clamp(0.0, f64::from(u16::MAX)) as u16,
            file_size: file_size.min(u64::from(u32::MAX)) as u32,
            track_number: t.track_no.unwrap_or(0),
            year: t.year.and_then(|y| u16::try_from(y).ok()).unwrap_or(0),
            rating: rating(t.rating),
            color: color_index(t.color),
            file_type: file_type(&device_path),
            autoload_hotcues: true,
            artwork_path: match covers.source(local) {
                Some(src) => match export.import_artwork(&src) {
                    Ok(p) => p,
                    Err(e) => {
                        warnings.push(Warning::new(
                            WarningKind::InvalidValue,
                            format!("{}: cover not exported: {e}", t.path),
                        ));
                        String::new()
                    }
                },
                None => String::new(),
            },
            ..Default::default()
        };
        let added = export.add_track(&track).map_err(rb)?;
        ids.push(added.id);
        if !added.is_new {
            continue;
        }

        // Analysis files.
        let stored = lib.and_then(|l| l.waveform(t.id).ok().flatten());
        let waveform: Option<Waveform> = match stored {
            Some(w) if w.version == analysis::waveform::VERSION => Some(w),
            _ => match decode::decode_mono(local, analysis::ANALYSIS_RATE) {
                Ok(d) => Some(analysis::waveform::compute(&d.samples, d.rate)),
                Err(_) => {
                    warnings.push(Warning::new(
                        WarningKind::MissingFile,
                        format!("{}: no waveform (file not readable)", t.path),
                    ));
                    None
                }
            },
        };
        if et.beat_markers.is_empty() {
            warnings.push(Warning::new(
                WarningKind::InvalidValue,
                format!("{}: no beatgrid – analyse the track first", t.path),
            ));
        }
        let input = AnlzInput {
            device_path: &device_path,
            duration_sec: duration,
            file_size,
            is_mp3: matches!(track.file_type, FileType::Mp3),
            markers: &et.beat_markers,
            cues: &et.cues,
            waveform: waveform.as_ref(),
        };
        let dir = root.join("PIONEER/USBANLZ").join(anlz_folder(&device_path));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("ANLZ0000.DAT"), anlz::dat(&input))?;
        fs::write(dir.join("ANLZ0000.EXT"), anlz::ext(&input))?;
    }

    add_nodes(&mut export, &set.nodes, PlaylistTreeNodeId::root(), &ids)?;
    export.save().map_err(rb)?;
    fs::write(
        root.join(MARKER),
        format!(
            "Written by OpenCrate {} – OpenCrate may replace this export.\n",
            crate::VERSION
        ),
    )?;
    Ok(warnings)
}

/// Finds the cover of a track: the front cover embedded in its tags, else an image file such as
/// `cover.jpg` in its folder. Embedded images are written to a temporary file (one per distinct
/// image), since rekordcrate imports artwork from files.
struct Covers {
    dir: tempfile::TempDir,
    by_content: HashMap<u64, PathBuf>,
}

/// Image files next to the audio that DJ and music programs use as album cover.
const FOLDER_COVERS: [&str; 6] = ["cover", "folder", "front", "album", "Cover", "Folder"];

impl Covers {
    fn new() -> Result<Self> {
        Ok(Self {
            dir: tempfile::tempdir()?,
            by_content: HashMap::new(),
        })
    }

    fn source(&mut self, audio: &Path) -> Option<PathBuf> {
        if let Some(p) = self.embedded(audio) {
            return Some(p);
        }
        let file = folder_cover(audio)?;
        let data = fs::read(&file).ok()?;
        self.dedup(&data, || Some(file.clone()))
    }

    /// One file per distinct image, so tracks with the same cover share one artwork.
    fn dedup(&mut self, data: &[u8], create: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        data.hash(&mut h);
        let key = h.finish();
        if let Some(p) = self.by_content.get(&key) {
            return Some(p.clone());
        }
        let path = create()?;
        self.by_content.insert(key, path.clone());
        Some(path)
    }

    fn embedded(&mut self, audio: &Path) -> Option<PathBuf> {
        use lofty::file::TaggedFileExt;
        use lofty::picture::PictureType;
        let opts = lofty::config::ParseOptions::new().read_properties(false);
        let tagged = lofty::probe::Probe::open(audio)
            .ok()?
            .options(opts)
            .read()
            .ok()?;
        let pics: Vec<&lofty::picture::Picture> =
            tagged.tags().iter().flat_map(|t| t.pictures()).collect();
        let pic = pics
            .iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .or_else(|| pics.first())?;
        let data = pic.data();
        let ext = image_extension(data)?;
        let path = self
            .dir
            .path()
            .join(format!("cover{}.{ext}", self.by_content.len()));
        self.dedup(data, || fs::write(&path, data).ok().map(|()| path.clone()))
    }
}

/// File extension for the image formats rekordcrate decodes, from the data's magic bytes.
fn image_extension(data: &[u8]) -> Option<&'static str> {
    match data {
        [0xFF, 0xD8, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', ..] => Some("gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

fn folder_cover(audio: &Path) -> Option<PathBuf> {
    let dir = audio.parent()?;
    for name in FOLDER_COVERS {
        for ext in ["jpg", "jpeg", "png"] {
            let p = dir.join(format!("{name}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn add_nodes(
    export: &mut DeviceExport,
    nodes: &[ImportedNode],
    parent: PlaylistTreeNodeId,
    ids: &[PdbTrackId],
) -> Result<()> {
    for n in nodes {
        let name = if n.name.trim().is_empty() {
            "Unnamed"
        } else {
            n.name.as_str()
        };
        if n.kind == NodeKind::Folder {
            let folder = export.create_playlist_folder(name, parent).map_err(rb)?;
            add_nodes(export, &n.children, folder, ids)?;
        } else {
            // Crates become playlists on the players.
            let pl = export.create_playlist(name, parent).map_err(rb)?;
            for &i in &n.tracks {
                export.add_track_to_playlist(pl, ids[i]).map_err(rb)?;
            }
        }
    }
    Ok(())
}
